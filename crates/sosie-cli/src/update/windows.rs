use super::*;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use winsafe::{co, GetSystemDirectory, SHGetKnownFolderPath};

pub const LOCATIONS: [&str; 2] = [r"sosie\bin", r"sosie\latest"];
pub const CACHE: &str = ".sosie.zip";
pub const EXE: &str = "sosie.exe";
const BACKUP: &str = ".sosie.old.exe";
const REPARSE_POINT: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x00200000;
const DELETE_ON_CLOSE: u32 = 0x04000000;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_DELETE: u32 = 4;
const GENERIC_READ: u32 = 0x80000000;
const DELETE: u32 = 0x00010000;
const SHARING_VIOLATION: i32 = 32;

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
    let done = action()?;
    if let Some(dir) = path.parent() {
        sweep(dir);
    }
    Ok(done)
}

fn numbered(name: &str) -> bool {
    name.strip_prefix(".sosie-update-")
        .and_then(|id| Some((id, id.parse::<u32>().ok()?)))
        .is_some_and(|(id, number)| number.to_string() == id)
}

fn hex(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn stray(name: &str) -> bool {
    let staged = name
        .strip_prefix(".sosie-")
        .and_then(|rest| rest.split_once('.'))
        .is_some_and(|(id, end)| {
            id.len() == 32 && hex(id) && matches!(end, "old.zip" | "zip" | "exe" | "txt")
        });
    let replaced = name
        .strip_prefix("sosie.exe~RF")
        .and_then(|rest| rest.strip_suffix(".TMP"))
        .is_some_and(|id| (1..=16).contains(&id.len()) && hex(id));
    staged || replaced
}

fn sweep(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (name, path) = (entry.file_name(), entry.path());
        let (Some(name), Ok(meta)) = (name.to_str(), entry.metadata()) else {
            continue;
        };
        if !valid(&meta) {
            continue;
        }
        if meta.is_dir() && numbered(name) {
            let aside = unused(dir);
            if fs::rename(&path, &aside).is_ok() {
                let _ = fs::remove_dir_all(&aside);
            }
        } else if meta.is_file() && stray(name) {
            let _ = fs::OpenOptions::new()
                .access_mode(DELETE)
                .share_mode(0)
                .custom_flags(OPEN_REPARSE_POINT | DELETE_ON_CLOSE)
                .open(path);
        }
    }
}

pub fn in_use(error: &io::Error) -> bool {
    error.raw_os_error() == Some(SHARING_VIOLATION)
}

pub fn pin(path: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
}

pub fn publish(latest: &Path, new: &FileState, dir: &Path, old: &FileState) -> io::Result<()> {
    let exe = dir.join(EXE);
    let backup = dir.join(BACKUP);
    if fs::symlink_metadata(&backup).is_ok() {
        return Err(io::Error::other(format!(
            "{} remains from an earlier update. Close running sosie processes and retry",
            backup.display()
        )));
    }
    step(&exe, old, &backup, None)?;
    let Err(e) = step(&latest.join(EXE), new, &exe, None) else {
        return Ok(());
    };
    let Err(restore) = step(&backup, old, &exe, None) else {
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
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        $administrators = [Security.Principal.SecurityIdentifier]'S-1-5-32-544'
        $member = [Security.Claims.ClaimTypes]::GroupSid, [Security.Claims.ClaimTypes]::DenyOnlySid |
            Where-Object { $identity.HasClaim($_, $administrators.Value) }
        $owners = @($identity.User)
        if ($member) { $owners += $administrators }
        $dir = $pwd.Path
        foreach ($path in @($env:SOSIE_ROOT, [IO.Path]::GetDirectoryName($dir), $dir, "$dir\sosie.exe", "$dir\.sosie.zip")) {
            $acl = if ([IO.Directory]::Exists($path)) { [IO.Directory]::GetAccessControl($path) } else { [IO.File]::GetAccessControl($path) }
            if ($owners -notcontains $acl.GetOwner([Security.Principal.SecurityIdentifier])) { exit 1 }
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
