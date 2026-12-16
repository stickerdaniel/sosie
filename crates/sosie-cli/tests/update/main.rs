#![forbid(unsafe_code)]

#[path = "../../src/main.rs"]
mod standalone;

use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let installer = std::env::var_os("SOSIE_INSTALL_DIR").is_some()
        && std::env::args_os().skip(1).eq(["--version"]);
    if installer || std::env::var_os("SOSIE_TEST_ROOT").is_some() {
        return standalone::main();
    }
    let python = if cfg!(windows) { "python" } else { "python3" };
    let status = Command::new(python)
        .arg("tests/update/verify.py")
        .arg(std::env::current_exe().unwrap())
        .arg(env!("CARGO_BIN_EXE_sosie"))
        .arg(env!("CARGO_TARGET_TMPDIR"))
        .env("CARGO", env!("CARGO"))
        .status()
        .unwrap();
    assert!(status.success());
    ExitCode::SUCCESS
}
