use super::*;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use winsafe::{co, GetSystemDirectory, SHGetKnownFolderPath};

pub const LOCATIONS: [&str; 2] = [r"sosie\bin", r"sosie\latest"];
pub const CACHE: &str = ".sosie.zip";
pub const EXE: &str = "sosie.exe";
const REPARSE_POINT: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x00200000;

pub fn root() -> io::Result<PathBuf> {
    SHGetKnownFolderPath(&co::KNOWNFOLDERID::LocalAppData, co::KF::DEFAULT, None)
        .map(PathBuf::from)
        .map_err(|e| io::Error::other(e.to_string()))
}

pub fn valid(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & REPARSE_POINT == 0
}

pub fn identity(file: &fs::File) -> io::Result<(u64, u64)> {
    let info = winapi_util::file::information(file)?;
    if info.number_of_links() != 1 || !valid(&file.metadata()?) {
        return Err(refuse("expected a regular file with one link"));
    }
    Ok((info.volume_serial_number(), info.file_index()))
}

pub fn private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir(dir)
}

pub fn locked<T>(path: &Path, action: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || !valid(&meta) => {
            return Err(refuse("invalid installer lock"))
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| io::Error::other(format!("installer busy or lock unavailable: {e}")))?;
    identity(&lock)?;
    action()
}

fn powershell() -> io::Result<Command> {
    let system = PathBuf::from(GetSystemDirectory().map_err(|e| io::Error::other(e.to_string()))?);
    let windows = system
        .parent()
        .ok_or_else(|| refuse("missing Windows directory"))?;
    let shell = system.join(r"WindowsPowerShell\v1.0");
    let mut cmd = Command::new(shell.join("powershell.exe"));
    cmd.env_clear()
        .env("SystemRoot", windows)
        .env("WINDIR", windows)
        .env("PATH", &system)
        .env("PSModulePath", shell.join("Modules"))
        .env("PROCESSOR_ARCHITECTURE", "AMD64")
        .env("PSModuleAnalysisCachePath", "NUL")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"]);
    Ok(cmd)
}

pub fn check_owner(dir: &Path, root: &Path) -> io::Result<()> {
    let result = powershell()?
        .current_dir(dir)
        .env("SOSIE_ROOT", root)
        .env("TEMP", dir)
        .env("TMP", dir)
        .arg(r#"$ErrorActionPreference = 'Stop'
        $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
        foreach ($file in @($env:SOSIE_ROOT, (Split-Path $pwd.Path), $pwd.Path, '.\sosie.exe', '.\.sosie.zip')) {
            if ((Get-Acl -LiteralPath $file).GetOwner([Security.Principal.SecurityIdentifier]) -ne $sid) { exit 1 }
        }
        exit 0"#).output()?;
    if !result.status.success() {
        return Err(refuse("could not verify the installation owner"));
    }
    Ok(())
}

pub fn installer() -> io::Result<Command> {
    let mut cmd = powershell()?;
    cmd.arg(concat!(
        "$ErrorActionPreference = 'Stop'\ntry { & {\n",
        include_str!("../../../../site/static/install.ps1"),
        "\n} -NoPath\nexit 0\n} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"
    ));
    Ok(cmd)
}
