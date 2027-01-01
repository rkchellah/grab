//! Reads grab.exe itself, because Windows functions that look a manifest up by
//! name return the first one and hide a second.
//! File layout: https://learn.microsoft.com/en-us/windows/win32/debug/pe-format

const RT_MANIFEST: usize = 24;

fn number(bytes: &[u8], at: usize, size: usize) -> usize {
    bytes[at..at + size]
        .iter()
        .rev()
        .fold(0, |total, byte| total << 8 | usize::from(*byte))
}

/// The id and offset of each entry in one folder of the resource section.
fn entries(resources: &[u8], folder: usize) -> Vec<(usize, usize)> {
    let count = number(resources, folder + 12, 2) + number(resources, folder + 14, 2);
    (0..count)
        .map(|index| folder + 16 + index * 8)
        .map(|at| {
            // The top bit only says whether the entry is another folder.
            let offset = number(resources, at + 4, 4) & 0x7fff_ffff;
            (number(resources, at, 4), offset)
        })
        .collect()
}

fn manifests(exe: &[u8]) -> Vec<String> {
    let header = number(exe, 0x3c, 4);
    let sections = header + 24 + number(exe, header + 20, 2);
    let section = (0..number(exe, header + 6, 2))
        .map(|index| sections + index * 40)
        .find(|at| exe[*at..].starts_with(b".rsrc\0"));
    let Some(section) = section else {
        return Vec::new();
    };
    let address = number(exe, section + 12, 4);
    let resources = &exe[number(exe, section + 20, 4)..];

    entries(resources, 0)
        .into_iter()
        .filter(|(kind, _)| *kind == RT_MANIFEST)
        .flat_map(|(_, names)| entries(resources, names))
        .flat_map(|(_, languages)| entries(resources, languages))
        .map(|(_, data)| {
            let start = number(resources, data, 4) - address;
            let size = number(resources, data + 4, 4);
            String::from_utf8_lossy(&resources[start..start + size]).into_owned()
        })
        .collect()
}

#[test]
fn the_program_has_exactly_one_manifest() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_grab")).expect("grab.exe was built");
    let found = manifests(&exe);

    assert_eq!(found.len(), 1, "{found:#?}");
    for setting in [
        "Microsoft.Windows.Common-Controls",
        r#"level="asInvoker""#,
        "<ws2:longPathAware>true</ws2:longPathAware>",
    ] {
        assert!(
            found[0].contains(setting),
            "{setting} is missing: {}",
            found[0]
        );
    }
}
