use std::{env, error::Error, path::Path, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    replace_default_manifest()?;
    copy_aria2()?;

    let windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))?;
    Ok(())
}

/// Puts `manifest.xml` in the program in place of MinGW's default manifest.
///
/// GCC links a file named `default-manifest.o` into every program. If Tauri
/// adds a manifest as well, the program ends up with two. GCC looks for startup
/// files in `-B` folders first, so it finds ours and not its own:
/// <https://gcc.gnu.org/onlinedocs/gccint/Driver.html>
fn replace_default_manifest() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=manifest.rc");
    println!("cargo::rerun-if-changed=manifest.xml");

    let out_dir = env::var("OUT_DIR")?;
    // GCC splits the path to our file at a space, and the link then fails.
    if out_dir.contains(char::is_whitespace) {
        return Err(format!(
            "the build folder's path has a space in it, which MinGW cannot link. \
             Move the project or set CARGO_TARGET_DIR to a path without spaces. \
             Current path: {out_dir}"
        )
        .into());
    }
    let status = Command::new("windres")
        .args([
            "--input",
            "manifest.rc",
            "--output-format",
            "coff",
            "--output",
        ])
        .arg(Path::new(&out_dir).join("default-manifest.o"))
        .status()
        .map_err(|error| format!("could not run windres, which comes with MinGW: {error}"))?;
    if !status.success() {
        return Err(format!("windres failed: {status}").into());
    }

    println!("cargo::rustc-link-arg=-B{out_dir}");
    Ok(())
}

/// Puts aria2 beside the program, which is where Grab looks for it.
/// `npm run fetch:aria2` gets it. Without it Grab still builds and opens, and
/// says that the download engine is missing.
fn copy_aria2() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=binaries");

    let source = Path::new("binaries/aria2c.exe");
    if !source.exists() {
        return Ok(());
    }
    // OUT_DIR is somewhere below target/debug or target/release.
    let profile = env::var("PROFILE")?;
    let out_dir = env::var("OUT_DIR")?;
    let target = Path::new(&out_dir)
        .ancestors()
        .find(|folder| folder.ends_with(&profile))
        .ok_or("could not find the folder the program is built into")?;
    std::fs::copy(source, target.join("aria2c.exe"))?;
    Ok(())
}
