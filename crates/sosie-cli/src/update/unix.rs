use super::*;
use nix::unistd::{geteuid, getuid, User};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};

pub const LOCATIONS: [&str; 2] = [".local/bin", ".local/share/sosie/latest"];
pub const CACHE: &str = ".sosie.tar.gz";
pub const EXE: &str = "sosie";

pub fn root() -> io::Result<PathBuf> {
    let uid = getuid();
    if uid != geteuid() {
        return Err(refuse("the effective user differs from the login user"));
    }
    User::from_uid(uid)?
        .map(|user| user.dir)
        .ok_or_else(|| refuse("unknown home directory"))
}

pub fn valid(meta: &fs::Metadata) -> bool {
    meta.uid() == getuid().as_raw()
}

pub fn identity(file: &fs::File) -> io::Result<(u64, u64)> {
    let meta = file.metadata()?;
    if !valid(&meta) || meta.nlink() != 1 || meta.mode() & 0o6000 != 0 {
        return Err(refuse(
            "expected a user-owned file with one link and no set-ID bits",
        ));
    }
    Ok((meta.dev(), meta.ino()))
}

pub fn private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(dir)
}

pub fn locked<T>(path: &Path, action: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    private_dir(path).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            io::Error::other(format!(
                "installer busy, remove {} only if no installer is running",
                path.display()
            ))
        } else {
            e
        }
    })?;
    let result = action();
    if let Err(e) = fs::remove_dir(path) {
        let _ = writeln!(
            io::stderr(),
            "sosie: could not remove {} after update: {e}",
            path.display()
        );
    }
    result
}

pub fn in_use(_: &io::Error) -> bool {
    false
}

pub fn pin(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}

pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    rename(from, to)
}

pub fn publish(
    _: &Wait,
    latest: &Path,
    new: &FileState,
    dir: &Path,
    old: &FileState,
) -> io::Result<()> {
    step(&latest.join(EXE), new, &dir.join(EXE), Some(old))
}

pub fn installer() -> io::Result<Command> {
    let mut cmd = Command::new("/bin/sh");
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .args(["-c", include_str!("../../../../site/static/install")]);
    Ok(cmd)
}
