// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork: the version in a program's VERSIONINFO, for the build scripts of `apps/mailcraft`
//! and `apps/mailcraft-cli`. `winresource` fills in Cargo's three numbers and its `0.20.0+1`; ours
//! is `0.20.0.1`, and Windows Installer replaces a program only when its version differs.)

use winresource::{VersionInfo, WindowsResource};

/// Puts our form of the package's version into `res`; a number over 65535 is an error.
pub fn set(res: &mut WindowsResource) -> Result<(), String> {
    let version = std::env::var("CARGO_PKG_VERSION").map_err(|e| format!("CARGO_PKG_VERSION: {e}"))?.replace('+', ".");
    let mut numbers = [0u16; 4];
    let core = version.split('-').next().unwrap_or_default();
    for (i, text) in core.split('.').enumerate() {
        let number = numbers.get_mut(i).ok_or_else(|| format!("version {version}: more than four numbers"))?;
        *number = text.parse().map_err(|_| format!("version {version}: Windows takes numbers up to 65535, not {text}"))?;
    }
    let packed = numbers.iter().fold(0u64, |all, n| (all << 16) | u64::from(*n));
    res.set_version_info(VersionInfo::FILEVERSION, packed)
        .set_version_info(VersionInfo::PRODUCTVERSION, packed)
        .set("FileVersion", &version)
        .set("ProductVersion", &version);
    Ok(())
}
