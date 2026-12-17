#![forbid(unsafe_code)]

mod update;

#[cfg(not(test))]
use sosie_cli::run;
#[cfg(test)]
use update::fixture::run;

pub(crate) fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut stdout = std::io::stdout().lock();
    sosie_cli::exit(if args == ["update"] {
        update::run(&mut stdout)
    } else {
        run(args, &mut stdout)
    })
}
