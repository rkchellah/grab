//! File names. Everything a server says about a name is untrusted.

use percent_encoding::percent_decode_str;

const FALLBACK: &str = "download";
/// Windows allows 255 UTF-16 units; this leaves room for a number.
const LONGEST: usize = 200;
/// A title can run to hundreds of characters (a Facebook one had 645).
const TITLE: usize = 100;

/// What Grab may hand to Windows to open: video, sound, pictures, PDF and plain
/// text. A list of what is safe, because a list of what is dangerous is never
/// complete. Left out on purpose: WMA and WMV, which can carry commands, and
/// SVG, which can carry script.
const OPENABLE: [&str; 20] = [
    "mp4", "mkv", "webm", "mov", "avi", "m4v", // video
    "mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", // sound
    "jpg", "jpeg", "png", "gif", "webp", // pictures
    "pdf", "txt",
];

/// Whether the file of this name may be opened. A name that `clean` would
/// change is not one Grab gave, and is refused.
pub fn can_open(name: &str) -> bool {
    let ending = split(name).1.strip_prefix('.').unwrap_or_default();
    clean(name) == name
        && OPENABLE
            .iter()
            .any(|safe| ending.eq_ignore_ascii_case(safe))
}

/// `current` renamed to `stem`, keeping its ending. `None` if Windows would not
/// take the name, or if it would change the ending. The rules are `clean`'s,
/// from https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file
pub fn renamed(current: &str, stem: &str) -> Option<String> {
    let ending = split(current).1;
    let new = format!("{stem}{ending}");
    let fine = !stem.is_empty() && clean(&new) == new && split(&new).1 == ending;
    fine.then_some(new)
}

/// The name a server asks for, or the last part of the link, made safe.
pub fn from_reply(
    disposition: Option<&str>,
    link_path: &str,
    content_type: Option<&str>,
) -> String {
    let asked = disposition.and_then(from_disposition);
    let last = link_path.rsplit('/').find(|part| !part.is_empty());
    let from_link = || last.map(|part| percent_decode_str(part).decode_utf8_lossy().into_owned());
    let name = clean(&asked.or_else(from_link).unwrap_or_default());
    // A name with no ending at all says nothing to Windows of what the file is.
    // One that is there is never replaced or doubted.
    match content_type.and_then(picture_ending) {
        Some(ending) if !name.contains('.') => clean(&format!("{name}.{ending}")),
        _ => name,
    }
}

/// The ending for the few kinds of picture that a link often serves without
/// one, such as `.../Abc123?format=jpg`. The media types are as registered:
/// https://www.iana.org/assignments/media-types/media-types.xhtml#image
fn picture_ending(content_type: &str) -> Option<&'static str> {
    let kind = content_type.split(';').next().unwrap_or_default().trim();
    [
        ("image/jpeg", "jpg"),
        ("image/png", "png"),
        ("image/gif", "gif"),
        ("image/webp", "webp"),
        ("image/avif", "avif"),
    ]
    .iter()
    .find(|(known, _)| kind.eq_ignore_ascii_case(known))
    .map(|(_, ending)| *ending)
}

/// Reads `filename*` or `filename` from a Content-Disposition header (RFC 6266).
fn from_disposition(header: &str) -> Option<String> {
    let mut plain = None;
    for (key, value) in parameters(header) {
        if key.eq_ignore_ascii_case("filename*") {
            // charset'language'percent-encoded
            let mut fields = value.splitn(3, '\'');
            let charset = fields.next()?;
            if let Some(encoded) = fields.nth(1)
                && charset.eq_ignore_ascii_case("utf-8")
                && let Ok(name) = percent_decode_str(encoded).decode_utf8()
            {
                return Some(name.into_owned());
            }
        } else if key.eq_ignore_ascii_case("filename") {
            plain = Some(value);
        }
    }
    plain
}

/// Splits `a; b=c; d="e;f"` into its named values, keeping quoted text whole.
fn parameters(header: &str) -> Vec<(String, String)> {
    let mut parts = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in header.chars() {
        let Some(part) = parts.last_mut() else { break };
        if escaped {
            part.push(c);
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == ';' && !quoted {
            parts.push(String::new());
        } else {
            part.push(c);
        }
    }
    parts
        .iter()
        .filter_map(|part| part.split_once('='))
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .collect()
}

/// A file name from a video's title, which can hold anything.
pub fn from_title(title: &str, ending: &str) -> String {
    // A slash in a title is not a folder, so keep what is on both sides.
    let short: String = title
        .chars()
        .map(|c| if matches!(c, '/' | '\\') { '_' } else { c })
        .take(TITLE)
        .collect();
    let short = short.trim().trim_end_matches('.');
    let short = if short.is_empty() { "video" } else { short };
    clean(&format!("{short}.{ending}"))
}

/// A single file name that Windows accepts and that cannot leave its folder.
pub fn clean(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        // These reorder text on screen, so "gpj.exe" can pose as "exe.jpg".
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = kept.trim_start().trim_end_matches([' ', '.']);
    if trimmed.is_empty() {
        return FALLBACK.to_string();
    }
    // Cut again after: the new ending can be longer than the one it replaces.
    let short = shorten(&without_shell_ending(shorten(trimmed)));
    if is_device(&short) || is_shell_name(&short) {
        format!("_{short}")
    } else {
        short
    }
}

/// Windows Explorer acts on some files by itself, on no more than showing their
/// folder, and a caught download reaches the folder without a click. The endings
/// and names here, and in `is_device`, are those Chrome will not save:
/// `IsShellIntegratedExtension` in net/base/filename_util_internal.cc and
/// `IsReservedNameOnWindows` in base/files/file_util.cc, read 2027-01-02 at
/// https://chromium.googlesource.com/chromium/src/+/main/
/// One is added to them, `library-ms`: Explorer signs in to another computer
/// from merely entering its folder (CVE-2025-24054),
/// https://research.checkpoint.com/2025/cve-2025-24054-ntlm-exploit-in-the-wild/
const SHELL_ENDINGS: [&str; 5] = ["local", "lnk", "scf", "url", "library-ms"];

/// `name` with such an ending replaced, as Chrome replaces it. A leading dot
/// counts: to Windows, `.lnk` is a shortcut.
fn without_shell_ending(name: String) -> String {
    let Some((stem, ending)) = name.rsplit_once('.') else {
        return name;
    };
    // A class id as the ending hides what the file is (CVE-2004-0420).
    let class_id = ending.starts_with('{') && ending.ends_with('}');
    let known = SHELL_ENDINGS
        .iter()
        .any(|shell| ending.eq_ignore_ascii_case(shell));
    if class_id || known {
        format!("{stem}.download")
    } else {
        name
    }
}

/// The names Explorer reads to decide how to show the folder they are in.
fn is_shell_name(name: &str) -> bool {
    ["desktop.ini", "thumbs.db"]
        .iter()
        .any(|shell| name.eq_ignore_ascii_case(shell))
}

/// Names Windows keeps for devices, with or without an extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    let stem = stem.trim_end().to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return true;
    }
    let number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    number.is_some_and(|n| {
        let mut chars = n.chars();
        matches!(chars.next(), Some('0'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
    })
}

/// `("report", ".pdf")`. A leading dot is part of the name, not an extension.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn shorten(name: &str) -> String {
    if units(name) <= LONGEST {
        return name.to_string();
    }
    let (stem, extension) = split(name);
    let extension = if units(extension) > 20 { "" } else { extension };
    format!("{}{extension}", cut(stem, LONGEST - units(extension)))
}

/// As much of `text` as fits in `room` UTF-16 units, not ending in a space or
/// a dot.
fn cut(text: &str, room: usize) -> &str {
    let mut used = 0;
    let end = text
        .char_indices()
        .find(|(_, c)| {
            used += c.len_utf16();
            used > room
        })
        .map_or(text.len(), |(at, _)| at);
    text[..end].trim_end_matches([' ', '.'])
}

/// `name`, then `report (1).pdf`, `report (2).pdf` and so on, as Chrome and
/// Explorer number a file whose name is taken. A number after a dot would read
/// as a version: `tool-v5.2.1.zip` is not a newer `tool-v5.2.zip`.
pub fn candidates(name: &str) -> impl Iterator<Item = String> {
    let (stem, extension) = split(name);
    // An ending too long to be a file type is cut like the rest of the name.
    let (stem, extension) = if units(extension) > 20 {
        (name.to_string(), String::new())
    } else {
        (stem.to_string(), extension.to_string())
    };
    std::iter::once(name.to_string()).chain((1..10_000).map(move |n| {
        // A longer name than `clean` gives could not be opened or renamed.
        let number = format!(" ({n})");
        let room = LONGEST - units(&number) - units(&extension);
        format!("{}{number}{extension}", cut(&stem, room))
    }))
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, can_open, candidates, clean, from_reply, from_title, renamed, units};

    #[test]
    fn hostile_names_stay_one_harmless_file_name() {
        for (raw, safe) in [
            ("../../Windows/evil.dll", "evil.dll"),
            ("..\\..\\evil.exe", "evil.exe"),
            ("C:\\Windows\\notepad.exe", "notepad.exe"),
            ("..", "download"),
            ("", "download"),
            ("a:b.txt", "a_b.txt"),
            ("what?<>|*\".zip", "what______.zip"),
            ("line\r\nbreak\0.txt", "line__break_.txt"),
            ("trailing. . ", "trailing"),
            ("CON", "_CON"),
            ("nul.tar.gz", "_nul.tar.gz"),
            ("com1 .txt", "_com1 .txt"),
            ("LPT²", "_LPT²"),
            ("comet.txt", "comet.txt"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"),
            (".gitignore", ".gitignore"),
        ] {
            assert_eq!(clean(raw), safe, "for {raw:?}");
        }
    }

    #[test]
    fn names_windows_acts_on_by_itself_are_made_harmless() {
        for (given, kept) in [
            ("a.lnk", "a.download"),
            ("a.LNK", "a.download"),
            ("a.lnk.", "a.download"),
            ("a.Lnk . ", "a.download"),
            ("a.scf", "a.download"),
            ("a.url", "a.download"),
            ("grab.exe.local", "grab.exe.download"),
            ("x.library-ms", "x.download"),
            (".lnk", ".download"),
            ("a.{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "a.download"),
            ("desktop.ini", "_desktop.ini"),
            ("Desktop.INI. ", "_Desktop.INI"),
            ("thumbs.db", "_thumbs.db"),
            ("clock$.txt", "_clock$.txt"),
            // Only the whole name and the last ending count.
            ("my desktop.ini", "my desktop.ini"),
            ("a.lnk.txt", "a.lnk.txt"),
            ("lnk", "lnk"),
        ] {
            assert_eq!(clean(given), kept, "{given}");
            assert_eq!(clean(kept), kept, "{given} again");
        }
        // Each way a name comes in.
        assert_eq!(from_reply(None, "/a.lnk%20", None), "a.download");
        let asked = from_reply(Some("attachment; filename=a.url"), "/x", None);
        assert_eq!(asked, "a.download");
        assert_eq!(from_title("desktop", "ini"), "_desktop.ini");
        assert_eq!(renamed("a.ini", "desktop"), None);
        assert_eq!(renamed("desktop.txt", "thumbs"), Some("thumbs.txt".into()));
        // Cut to length, a name must not end in what was further along it.
        let long = format!("{}.lnk.{}", "a".repeat(LONGEST - 4), "b".repeat(30));
        assert!(clean(&long).ends_with("a.download"), "{}", clean(&long));
    }

    #[test]
    fn only_harmless_kinds_of_file_can_be_opened() {
        for name in ["a.mp4", "a.M4A", "my photo.JPeg", "x.exe.pdf", "notes.txt"] {
            assert!(can_open(name), "{name}");
        }
        for name in [
            "a.exe",
            "a.bat",
            "a.ps1",
            "a.js",
            "a.vbs",
            "a.msi",
            "a.scr",
            "a.lnk",
            "a.url",
            "a.html",
            "a.svg",
            "a.docx",
            "a.xlsm",
            "a.zip",
            "a.wmv",
            "a.mp4.exe",
            "mp4",
            ".mp4",
            "a.exe:b.txt",
            "a.txt ",
            "a.txt.",
            "photo\u{202e}gpj.txt",
        ] {
            assert!(!can_open(name), "{name:?}");
        }
    }

    #[test]
    fn a_new_name_keeps_the_ending_and_follows_windows() {
        let pdf = |stem| renamed("report.pdf", stem);
        assert_eq!(pdf("March.final").as_deref(), Some("March.final.pdf"));
        assert_eq!(pdf("a.exe").as_deref(), Some("a.exe.pdf"));
        for stem in [
            "", " a", "a/b", "..\\a", "a:b", "a?", "a\"b", "a\n", "CON", "nul", "com1",
        ] {
            assert_eq!(pdf(stem), None, "{stem:?}");
        }
        assert_eq!(pdf(&"x".repeat(LONGEST)), None);
        assert_eq!(renamed("README", "NOTES").as_deref(), Some("NOTES"));
        for stem in ["run.exe", "a.", "a "] {
            assert_eq!(renamed("README", stem), None, "{stem:?}");
        }
    }

    #[test]
    fn long_names_are_cut_and_keep_their_extension() {
        let long = clean(&format!("{}.iso", "é".repeat(400)));
        assert_eq!(units(&long), LONGEST);
        assert!(long.ends_with(".iso"));
    }

    #[test]
    fn the_server_name_wins_over_the_link() {
        let name = |header| from_reply(Some(header), "/files/link%20name.zip", None);
        assert_eq!(name("attachment; filename=\"a;b.pdf\""), "a;b.pdf");
        assert_eq!(name("attachment; filename=plain.txt"), "plain.txt");
        assert_eq!(
            name("attachment; filename=\"x.txt\"; filename*=UTF-8''%E2%82%AC.txt"),
            "€.txt"
        );
        assert_eq!(
            name("attachment; filename*=UTF-8''..%2F..%2Fup.txt"),
            "up.txt"
        );
        assert_eq!(name("inline"), "link name.zip");
        assert_eq!(from_reply(None, "/a/b%2F..%2Fc.bin", None), "c.bin");
        assert_eq!(from_reply(None, "/", None), "download");
    }

    #[test]
    fn a_picture_with_no_ending_gets_its_types_ending() {
        let name = |path, kind| from_reply(None, path, Some(kind));
        for (kind, ending) in [
            ("image/jpeg", "jpg"),
            ("image/png", "png"),
            ("image/gif", "gif"),
            ("image/webp", "webp"),
            ("image/avif", "avif"),
            ("IMAGE/JPEG; charset=binary", "jpg"),
        ] {
            assert_eq!(name("/media/Abc123", kind), format!("Abc123.{ending}"));
        }
        // An ending that is there stays, whatever the type says.
        assert_eq!(name("/setup.exe", "image/png"), "setup.exe");
        assert_eq!(name("/photo.jpg", "image/png"), "photo.jpg");
        assert_eq!(name("/me.at.home", "image/png"), "me.at.home");
        for kind in [
            "image/svg+xml",
            "image/jpegx",
            "text/plain",
            "video/mp4",
            "",
        ] {
            assert_eq!(name("/Abc123", kind), "Abc123", "{kind}");
        }
        assert_eq!(name("/", "image/gif"), "download.gif");
        let asked = from_reply(Some("attachment; filename=shot"), "/x", Some("image/png"));
        assert_eq!(asked, "shot.png");
    }

    #[test]
    fn numbers_go_before_the_extension() {
        let first: Vec<_> = candidates("report.pdf").take(3).collect();
        assert_eq!(first, ["report.pdf", "report (1).pdf", "report (2).pdf"]);
        let second = |name: &str| candidates(name).nth(1).unwrap();
        assert_eq!(second(".env"), ".env (1)");
        assert_eq!(second("scrcpy-win64-v5.2.zip"), "scrcpy-win64-v5.2 (1).zip");
        // A name as long as `clean` lets it be makes room for its number.
        for long in [
            format!("{}.pdf", "a".repeat(LONGEST - 4)),
            format!("{}.pdf", "\u{1f600}".repeat(150)),
            format!("a.{}", "b".repeat(LONGEST)),
        ] {
            let name = clean(&long);
            for numbered in [second(&name), candidates(&name).nth(9999).unwrap()] {
                assert!(units(&numbered) <= LONGEST, "{numbered}");
                assert_eq!(clean(&numbered), numbered);
            }
        }
    }
}
