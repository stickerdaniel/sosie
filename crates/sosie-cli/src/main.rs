#![forbid(unsafe_code)]

mod update;

pub(crate) fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut stdout = std::io::stdout().lock();
    sosie_cli::exit(if args == ["update"] {
        update::run(&mut stdout)
    } else {
        sosie_cli::run(args, &mut stdout)
    })
}
