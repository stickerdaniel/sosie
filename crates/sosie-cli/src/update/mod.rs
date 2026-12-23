use sosie_cli::{Error, Status};
use std::cell::Cell;
use std::cmp::Ordering;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod platform;
use platform::{identity, CACHE, EXE};

#[cfg(test)]
#[path = "../../tests/update/fixture.rs"]
pub(super) mod fixture;
#[cfg(test)]
use fixture::rename;
#[cfg(not(test))]
use fs::rename;

fn refuse(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

fn stable(version: &str) -> io::Result<[u64; 3]> {
    let mut numbers = [0; 3];
    let mut parts = version.split('.');
    for number in &mut numbers {
        let part = parts.next().unwrap_or_default();
        *number = part
            .parse()
            .map_err(|_| refuse("expected a stable release"))?;
        if number.to_string() != part {
            return Err(refuse("expected a stable release"));
        }
    }
    if parts.next().is_some() {
        return Err(refuse("expected a stable release"));
    }
    Ok(numbers)
}

#[derive(PartialEq)]
struct FileState {
    id: (u64, u64),
    modified: std::time::SystemTime,
    size: u64,
}

fn regular(path: &Path) -> io::Result<FileState> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || !platform::valid(&meta) {
        return Err(refuse("expected a regular installation file"));
    }
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    Ok(FileState {
        id: identity(&file)?,
        modified: meta.modified()?,
        size: meta.len(),
    })
}

#[derive(PartialEq)]
struct Pair {
    image: FileState,
    archive: FileState,
}

const LIMIT: Duration = Duration::from_secs(30);

struct Wait<'a> {
    dir: &'a Path,
    since: Cell<Option<Instant>>,
}

impl Wait<'_> {
    fn retry<T>(&self, mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        loop {
            let error = match action() {
                Err(e) if platform::in_use(&e) => e,
                result => return result,
            };
            let since = self.since.get().unwrap_or_else(|| {
                let _ = writeln!(
                    io::stderr(),
                    "sosie: waiting up to {} seconds for another program to close a file in {}",
                    LIMIT.as_secs(),
                    self.dir.display()
                );
                let now = Instant::now();
                self.since.set(Some(now));
                now
            });
            if since.elapsed() >= LIMIT {
                return Err(io::Error::other(format!(
                    "another program still has a file in {} open, close that program and retry: {error}",
                    self.dir.display()
                )));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn step(from: &Path, source: &FileState, to: &Path, target: Option<&FileState>) -> io::Result<()> {
    let found = match fs::symlink_metadata(to) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        _ => Some(regular(to)?),
    };
    if regular(from)? != *source || found.as_ref() != target {
        return Err(refuse("a file changed before its move"));
    }
    platform::replace(from, to)
}

fn inspect(root: &Path, dir: &Path) -> io::Result<Pair> {
    let exe = dir.join(EXE);
    if !root.is_absolute()
        || !platform::LOCATIONS.iter().any(|p| root.join(p) == dir)
        || std::env::current_exe()? != exe
    {
        return Err(refuse(
            "expected the standalone executable in a standard installer directory",
        ));
    }
    for path in dir.ancestors() {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_dir() || ((cfg!(windows) || path.starts_with(root)) && !platform::valid(&meta))
        {
            return Err(refuse(
                "the installation directory is redirected or belongs to another user",
            ));
        }
    }
    let image = regular(&exe)?;
    #[cfg(target_os = "linux")]
    if identity(&fs::File::open("/proc/self/exe")?)? != image.id {
        return Err(refuse("the running file changed"));
    }
    let archive = regular(&dir.join(CACHE))
        .map_err(|e| refuse(&format!("missing or invalid installer archive: {e}")))?;
    #[cfg(windows)]
    platform::check_owner(dir, root)?;
    Ok(Pair { image, archive })
}

fn stage(dir: &Path, snapshot: &Path, pinned: Option<&str>) -> io::Result<(String, Pair)> {
    platform::private_dir(dir)?;
    fs::copy(snapshot, dir.join(CACHE))?;
    let mut cmd = platform::installer()?;
    cmd.current_dir(dir)
        .env("SOSIE_INSTALL_DIR", dir)
        .env("TMPDIR", dir)
        .env("TEMP", dir)
        .env("TMP", dir);
    if let Some(version) = pinned {
        cmd.env("SOSIE_VERSION", version)
            .env("SOSIE_CACHE_ONLY", "1");
    }
    #[cfg(test)]
    fixture::local_releases(&mut cmd);
    let output = cmd.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.lines().next().unwrap_or("no installer diagnostic");
        return Err(io::Error::other(format!(
            "installer failed ({}): {}",
            output.status,
            reason.replace(dir.to_string_lossy().as_ref(), "<stage>")
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut versions = stdout
        .lines()
        .filter(|line| !line.starts_with("sosie install: "));
    let version = versions
        .next()
        .and_then(|line| line.strip_prefix("sosie "))
        .ok_or_else(|| refuse("the installer returned no version"))?;
    if versions.next().is_some() || pinned.is_some_and(|p| p != version) {
        return Err(refuse("unexpected installer version"));
    }
    stable(version)?;
    let pair = Pair {
        image: regular(&dir.join(EXE))?,
        archive: regular(&dir.join(CACHE))?,
    };
    Ok((version.to_owned(), pair))
}

fn same(left: &Path, right: &Path) -> io::Result<bool> {
    let mut a = fs::File::open(left)?;
    let mut b = fs::File::open(right)?;
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let mut x = [0; 32768];
    let mut y = [0; 32768];
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(b.read(&mut y)? == 0);
        }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

fn apply(
    root: &Path,
    dir: &Path,
    before: Pair,
    work: &Path,
    installed: &str,
    retain: &mut bool,
) -> io::Result<String> {
    let current = stable(installed)?;
    let exe = dir.join(EXE);
    let cache = dir.join(CACHE);
    let original = work.join("original");
    let latest = work.join("latest");
    fs::copy(&cache, &original)?;
    let (version, candidate) = stage(&latest, &original, None)?;
    let verified = match stable(&version)?.cmp(&current) {
        Ordering::Less => return Err(refuse("refusing to downgrade")),
        Ordering::Equal => latest.clone(),
        Ordering::Greater => {
            let previous = work.join("previous");
            stage(&previous, &original, Some(installed))?;
            #[cfg(windows)]
            platform::prepare_publication(&latest, &original)?;
            previous
        }
    };
    let wait = Wait {
        dir,
        since: Cell::new(None),
    };
    let mut pins = Vec::new();
    for path in [&latest.join(EXE), &latest.join(CACHE), &original] {
        pins.push(wait.retry(|| platform::pin(path))?);
    }
    if inspect(root, dir)? != before {
        return Err(refuse("the installation changed during verification"));
    }
    if !same(&cache, &original)?
        || !same(&verified.join(CACHE), &original)?
        || !same(&verified.join(EXE), &exe)?
    {
        return Err(refuse(
            "the executable and cache do not match the installed release",
        ));
    }
    if version != installed {
        if candidate.image != regular(&latest.join(EXE))?
            || candidate.archive != regular(&latest.join(CACHE))?
            || same(&latest.join(EXE), &exe)?
        {
            return Err(refuse("expected a distinct, unchanged release candidate"));
        }
        let saved = regular(&original)?;
        wait.retry(|| {
            step(
                &latest.join(CACHE),
                &candidate.archive,
                &cache,
                Some(&before.archive),
            )
        })?;
        if let Err(e) = platform::publish(&wait, &latest, &candidate.image, dir, &before.image) {
            if let Err(rollback) =
                wait.retry(|| step(&original, &saved, &cache, Some(&candidate.archive)))
            {
                *retain = true;
                return Err(io::Error::other(format!(
                    "could not replace {}: {e}. Cache rollback failed: {rollback}. Restore {} from {}",
                    exe.display(), cache.display(), original.display()
                )));
            }
            return Err(io::Error::other(format!(
                "could not replace {}: {e}. Restored the original cache",
                exe.display()
            )));
        }
    }
    Ok(version)
}

fn update(root: &Path, installed: &str) -> io::Result<(String, PathBuf)> {
    if !cfg!(any(
        all(
            any(target_os = "linux", target_os = "macos"),
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(windows, target_arch = "x86_64")
    )) {
        return Err(refuse("unsupported release target"));
    }
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| refuse("missing installation directory"))?;
    let invoked = std::env::args_os()
        .next()
        .map(PathBuf::from)
        .ok_or_else(|| refuse("missing invocation path"))?;
    if invoked != Path::new(EXE)
        && !(cfg!(windows) && invoked == Path::new("sosie"))
        && std::path::absolute(invoked)? != exe
    {
        return Err(refuse("run the installer path directly"));
    }
    let before = inspect(root, dir)?;
    let version = platform::locked(&dir.join(".sosie.lock"), || {
        if inspect(root, dir)? != before {
            return Err(refuse("the installation changed before acquiring the lock"));
        }
        let work = dir.join(format!(".sosie-update-{}", std::process::id()));
        platform::private_dir(&work)?;
        let mut retain = false;
        let result = apply(root, dir, before, &work, installed, &mut retain);
        if !retain {
            if let Err(e) = fs::remove_dir_all(&work) {
                let _ = writeln!(
                    io::stderr(),
                    "sosie: could not clean up {}: {e}",
                    work.display()
                );
            }
        }
        result
    })?;
    Ok((version, exe))
}

pub fn run(stdout: &mut impl Write) -> Result<Status, Error> {
    let root = platform::root();
    let version = env!("CARGO_PKG_VERSION");
    #[cfg(test)]
    let (root, version) = fixture::installation(root, version);
    let (version, exe) = root.and_then(|root| update(&root, version)).map_err(|e| {
        let subject = "update".to_owned();
        let reason = format!("{e}. Use the official installer or your package manager.");
        if e.kind() == io::ErrorKind::InvalidInput {
            Error::Input { subject, reason }
        } else {
            Error::Failure { subject, reason }
        }
    })?;
    writeln!(stdout, "sosie {version} {}", exe.display()).map_err(|e| Error::Failure {
        subject: "stdout".into(),
        reason: format!(
            "verified sosie {version} at {} but could not report it: {e}",
            exe.display()
        ),
    })?;
    Ok(Status::Done)
}
