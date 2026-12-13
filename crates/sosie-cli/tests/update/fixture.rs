use std::{env, fs, io, path::Path, process::Command};

pub fn local_releases(cmd: &mut Command) {
    let port: u16 = env::var("SOSIE_TEST_PORT").unwrap().parse().unwrap();
    cmd.env(
        "SOSIE_RELEASES_URL",
        format!("http://127.0.0.1:{port}/releases"),
    );
}

pub fn rename(from: impl AsRef<Path>, to: &Path) -> io::Result<()> {
    let from = from.as_ref();
    let fault = env::var("SOSIE_TEST_FAULT").unwrap_or_default();
    if (to.ends_with(super::EXE) && matches!(fault.as_str(), "image" | "rollback"))
        || (from.ends_with("original") && fault == "rollback")
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    fs::rename(from, to)
}

pub fn installation(
    root: io::Result<std::path::PathBuf>,
    version: &'static str,
) -> (io::Result<std::path::PathBuf>, &'static str) {
    match env::var_os("SOSIE_TEST_ROOT") {
        Some(path) => (
            Ok(path.into()),
            option_env!("SOSIE_TEST_VERSION").unwrap_or("9.10.0"),
        ),
        None => (root, version),
    }
}
