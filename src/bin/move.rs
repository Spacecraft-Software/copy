use copy::cli::move_args::MoveArgs;
use std::process::ExitCode;

fn main() -> ExitCode {
    copy::cli::run::main::<MoveArgs>()
}
