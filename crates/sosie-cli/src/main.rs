#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    sosie_cli::exit(sosie_cli::run(
        std::env::args_os().skip(1),
        &mut std::io::stdout().lock(),
    ))
}
