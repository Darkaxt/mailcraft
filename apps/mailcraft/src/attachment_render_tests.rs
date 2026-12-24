// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;

#[test]
fn only_absolute_executables_are_considered() {
    assert!(absolute_file(PathBuf::from("pdfcraft-cli")).is_none());
    let dir = tempfile::tempdir().unwrap();
    assert!(absolute_file(dir.path().join("missing.exe")).is_none());
}

/// A helper written at `file`, which may be run or not (on Unix, whether its execute bits are
/// set), as its canonical path.
#[cfg(unix)]
fn helper(file: &Path, runs: bool) -> PathBuf {
    fs::write(file, b"").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(if runs { 0o755 } else { 0o644 })).unwrap();
    }
    #[cfg(not(unix))]
    let _ = runs;
    file.canonicalize().unwrap()
}

/// A helper that may not be run, one copied into `/usr/local/bin` without its execute
/// permission for instance, is passed over, and the folders after it are still looked in: it
/// would only fail as it is started.
#[cfg(unix)]
#[test]
fn a_helper_that_may_not_be_run_is_passed_over() {
    let dirs: Vec<tempfile::TempDir> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let paths: Vec<PathBuf> = dirs.iter().map(|dir| dir.path().to_path_buf()).collect();
    let name = "pdfcraft-cli";
    let intel = helper(&paths[2].join(name), true);
    helper(&paths[1].join(name), false);
    helper(&paths[0].join(name), false);
    assert_eq!(first_in(paths.clone(), name), Some(intel));
    let apple_silicon = helper(&paths[1].join(name), true);
    assert_eq!(first_in(paths.clone(), name), Some(apple_silicon));
    fs::remove_file(paths[1].join(name)).unwrap();
    fs::remove_file(paths[2].join(name)).unwrap();
    assert_eq!(first_in(paths, name), None);
}

#[test]
fn only_bounded_png_output_is_decoded() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("preview.png");
    fs::write(&file, b"<html>not an image</html>").unwrap();
    assert_eq!(read_bounded(&file, 3), Err(Error::TooLarge));
    assert_eq!(decode_png(&read_bounded(&file, MAX_PNG_BYTES).unwrap()), Err(Error::Invalid));
    let png = image::RgbaImage::new(MAX_SIDE + 1, 1);
    png.save(&file).unwrap();
    assert_eq!(decode_png(&fs::read(&file).unwrap()), Err(Error::Invalid));
}

#[cfg(any(windows, unix))]
#[test]
fn a_slow_helper_is_terminated() {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let (program, args) = (
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), "Start-Sleep -Seconds 120".into()],
    );
    #[cfg(unix)]
    let (program, args) = (PathBuf::from("/bin/sleep"), vec!["120".into()]);
    let now = Instant::now();
    let result = run_helper(
        &program,
        dir.path(),
        &args,
        &dir.path().join("preview.png"),
        MAX_PNG_BYTES,
        Stdio::null(),
        now + Duration::from_millis(100),
        &AtomicBool::new(false),
    );
    assert_eq!(result, Err(Error::TimedOut));
    // Stopped, not waited for: well short of the helper's own two minutes. Starting a helper
    // takes the system seconds when the machine is busy, so the bound is the helper's, not ours.
    assert!(now.elapsed() < Duration::from_secs(60), "the helper ran its course: {:?}", now.elapsed());
}
