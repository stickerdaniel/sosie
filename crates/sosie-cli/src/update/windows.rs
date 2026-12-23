use super::*;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use winsafe::{co, GetSystemDirectory, SHGetKnownFolderPath};

pub const LOCATIONS: [&str; 2] = [r"sosie\bin", r"sosie\latest"];
pub const CACHE: &str = ".sosie.zip";
pub const EXE: &str = "sosie.exe";
const BACKUP: &str = ".sosie.old.exe";
const REPARSE_POINT: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x00200000;
const FILE_SHARE_READ: u32 = 1;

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
    let _ = fs::remove_file(path.with_file_name(BACKUP));
    action()
}

pub fn publish(latest: &Path, dir: &Path) -> io::Result<()> {
    let exe = dir.join(EXE);
    let backup = dir.join(BACKUP);
    if fs::symlink_metadata(&backup).is_ok() {
        return Err(io::Error::other(format!(
            "{} remains from an earlier update. Close running sosie processes and retry",
            backup.display()
        )));
    }
    rename(&exe, &backup)?;
    let Err(e) = rename(latest.join(EXE), &exe) else {
        return Ok(());
    };
    let restored = match fs::symlink_metadata(&exe) {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(_) => rename(&backup, &exe),
    };
    let Err(restore) = restored else {
        return Err(e);
    };
    let dir = dir.display().to_string();
    let _ = writeln!(
        io::stderr(),
        "sosie: repair {dir} in PowerShell: $env:SOSIE_VERSION = $null; $env:SOSIE_RELEASES_URL = $null; $env:SOSIE_INSTALL_DIR = '{}'; & ([scriptblock]::Create((irm https://sosie.page/install.ps1))) -NoPath",
        dir.replace('\'', "''")
    );
    Err(io::Error::other(format!(
        "{e}. Could not restore it from {}: {restore}",
        backup.display()
    )))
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
        $dir = $pwd.Path
        foreach ($path in @($env:SOSIE_ROOT, [IO.Path]::GetDirectoryName($dir), $dir, "$dir\sosie.exe", "$dir\.sosie.zip")) {
            $acl = if ([IO.Directory]::Exists($path)) { [IO.Directory]::GetAccessControl($path) } else { [IO.File]::GetAccessControl($path) }
            if ($acl.GetOwner([Security.Principal.SecurityIdentifier]) -ne $sid) { exit 1 }
        }
        exit 0"#).output()?;
    if !result.status.success() {
        return Err(refuse("could not verify the installation owner"));
    }
    Ok(())
}

pub fn prepare_publication(latest: &Path, original: &Path) -> io::Result<()> {
    let mut cmd = powershell()?;
    let mut held_files = Vec::new();
    for (key, path) in [
        ("SOSIE_IMAGE", latest.join(EXE)),
        ("SOSIE_ARCHIVE", latest.join(CACHE)),
        ("SOSIE_BACKUP", original.to_owned()),
    ] {
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(&path)?;
        identity(&file)?;
        held_files.push(file);
        cmd.env(key, path);
    }
    let result = cmd
        .current_dir(latest)
        .env("TEMP", latest)
        .env("TMP", latest)
        .arg(
            r#"$ErrorActionPreference = 'Stop'
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        $sid = $identity.User
        foreach ($path in @($env:SOSIE_IMAGE, $env:SOSIE_ARCHIVE, $env:SOSIE_BACKUP)) {
            $acl = [IO.File]::GetAccessControl($path)
            $owner = $acl.GetOwner([Security.Principal.SecurityIdentifier])
            if ($owner -eq $sid) { continue }
            if ($owner -ne $identity.Owner) { exit 1 }
            $acl.SetOwner($sid)
            [IO.File]::SetAccessControl($path, $acl)
            $acl = [IO.File]::GetAccessControl($path)
            if ($acl.GetOwner([Security.Principal.SecurityIdentifier]) -ne $sid) { exit 1 }
        }
        exit 0"#,
        )
        .output()?;
    if !result.status.success() {
        return Err(refuse("could not verify the staged file owner"));
    }
    Ok(())
}

pub fn installer() -> io::Result<Command> {
    let mut cmd = powershell()?;
    cmd.env("PATHEXT", ".EXE");
    cmd.arg(concat!(
        "$ErrorActionPreference = 'Stop'\ntry { ",
        r#"Import-Module "$PSHOME\Modules\Microsoft.PowerShell.Management", "$PSHOME\Modules\Microsoft.PowerShell.Utility""#,
        "\n& {\n",
        include_str!("../../../../site/static/install.ps1"),
        "\n} -NoPath\nexit 0\n} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"
    ));
    Ok(cmd)
}
