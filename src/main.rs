use copy::cli::args::CLIArgs;
use std::process::ExitCode;

fn main() -> ExitCode {
    copy::cli::run::main::<CLIArgs>()
}
