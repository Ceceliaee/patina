use super::Result;
use crate::release::sha256_file;
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

const URL: &str =
    "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13-setup.exe";
const SHA256: &str = "db9a1038bbc0e53fef24f423fd609979bd578e942f1be1198db186d1c42652a3";

fn directory(name: &str) -> Result<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| format!("{name} must be an absolute path").into())
}

pub(super) fn compiler() -> Result<PathBuf> {
    Ok(directory("ProgramFiles(x86)")?
        .join("NSIS")
        .join("makensis.exe"))
}

fn verify_installer(path: &Path, expected: &str) -> Result<()> {
    if sha256_file(path)? != expected {
        return Err("NSIS installer hash mismatch".into());
    }
    Ok(())
}

fn verify_version(success: bool, stdout: &[u8]) -> Result<()> {
    if !success {
        return Err("makensis /VERSION failed".into());
    }
    let version = std::str::from_utf8(stdout)?;
    if !version.lines().eq(["v3.13"]) {
        return Err(format!("Unexpected NSIS version: {version:?}").into());
    }
    Ok(())
}

pub(super) fn install() -> Result<()> {
    let makensis = compiler()?;
    let stage = tempfile::tempdir_in(directory("RUNNER_TEMP")?)?;
    let installer = stage.path().join("nsis-3.13-setup.exe");
    let download = Command::new("curl.exe")
        .current_dir(stage.path())
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--retry", "3", "--output"])
        .arg(&installer)
        .arg(URL)
        .status()?;
    if !download.success() {
        return Err(format!("NSIS download failed ({download})").into());
    }
    verify_installer(&installer, SHA256)?;

    let mut setup = Command::new(&installer);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        setup.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let status = setup.current_dir(stage.path()).arg("/S").status()?;
    if !status.success() {
        return Err(format!("NSIS installation failed ({status})").into());
    }
    let version = Command::new(makensis).arg("/VERSION").output()?;
    verify_version(version.status.success(), &version.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_installer_fails_verification() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        let hash = sha256_file(file.path())?;
        verify_installer(file.path(), &hash)?;
        std::fs::write(file.path(), b"changed")?;
        assert!(verify_installer(file.path(), &hash).is_err());
        Ok(())
    }

    #[test]
    fn requires_success_and_exact_version() {
        for output in ["v3.13", "v3.13\n", "v3.13\r\n"] {
            assert!(verify_version(true, output.as_bytes()).is_ok());
        }
        for output in ["", "V3.13", "v3.12", "v3.13 ", "v3.13\nextra", "v3.13\n\n"] {
            assert!(verify_version(true, output.as_bytes()).is_err());
        }
        assert!(verify_version(false, b"v3.13").is_err());
    }
}
