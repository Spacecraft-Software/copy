// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `copy` and `move` do around their actual work: parsing, signals, and
//! turning the outcome into output and an exit code.

// Implements: CPY-SRS-041, CPY-SRS-050

use crate::appearance::Preferences;
use crate::cli::args::{CLIArgs, Commands};
use crate::cli::introspect::{self, MoveCommands};
use crate::cli::invocation::Invocation;
use crate::cli::move_args::MoveArgs;
use crate::cli::output::{Format, OutputArgs};
use crate::config::loader::load_config;
use crate::core::copy::{copy, multiple_copy};
use crate::core::move_op::{move_multiple, move_path};
use crate::error::CliResult;
use crate::problem::{DECLINED, Problem};
use crate::report::{ACTION_FIELDS, COPY_TOTALS, MOVE_TOTALS, Reporter, Severity};
use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use signal_hook::consts::signal::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// One of the two programs.
pub trait Program: Parser {
    const TOOL: &'static str;
    /// Totals that `--fields` can select, besides the fields of an action.
    const TOTALS: &'static [&'static str];
    /// The subcommands, which do not take part in the main grammar.
    type Command: Subcommand;

    fn output(&self) -> &OutputArgs;
    fn is_dry_run(&self) -> bool;
    /// Copy or move.
    ///
    /// # Errors
    /// Whatever stopped the work, or the failures of single files.
    fn run(self, reporter: &Reporter, abort: Arc<AtomicBool>) -> CliResult<()>;
    /// Run a subcommand.
    ///
    /// # Errors
    /// The problem to report.
    fn run_command(command: Self::Command, reporter: &Reporter) -> Result<(), Problem>;
}

impl Program for CLIArgs {
    const TOOL: &'static str = "copy";
    const TOTALS: &'static [&'static str] = &COPY_TOTALS;
    type Command = Commands;

    fn output(&self) -> &OutputArgs {
        &self.output
    }

    fn is_dry_run(&self) -> bool {
        self.dry_run
    }

    fn run(self, reporter: &Reporter, abort: Arc<AtomicBool>) -> CliResult<()> {
        let (sources, destination, mut options) = self.validate()?;
        options.abort = abort;
        options.reporter = reporter.clone();
        reporter.configure(&options.look);
        match sources.as_slice() {
            [source] => copy(source, &destination, &options)?,
            _ => multiple_copy(sources, destination, &options)?,
        }
        Ok(())
    }

    fn run_command(command: Commands, reporter: &Reporter) -> Result<(), Problem> {
        match command {
            Commands::Config { command } => command.execute(reporter),
            Commands::Schema { command } => introspect::schema::<Self>(&command, reporter),
            Commands::Describe => introspect::describe::<Self>(reporter),
        }
    }
}

impl Program for MoveArgs {
    const TOOL: &'static str = "move";
    const TOTALS: &'static [&'static str] = &MOVE_TOTALS;
    type Command = MoveCommands;

    fn output(&self) -> &OutputArgs {
        &self.output
    }

    fn is_dry_run(&self) -> bool {
        self.dry_run
    }

    fn run(self, reporter: &Reporter, abort: Arc<AtomicBool>) -> CliResult<()> {
        let (sources, destination, mut options) = self.validate()?;
        options.abort = abort;
        options.reporter = reporter.clone();
        reporter.configure(&options.look);
        match sources.as_slice() {
            [source] => move_path(source, &destination, &options)?,
            _ => move_multiple(sources, destination, &options)?,
        }
        Ok(())
    }

    fn run_command(command: MoveCommands, reporter: &Reporter) -> Result<(), Problem> {
        match command {
            MoveCommands::Schema { command } => introspect::schema::<Self>(&command, reporter),
            MoveCommands::Describe => introspect::describe::<Self>(reporter),
        }
    }
}

/// The grammar of a subcommand. The paths of the main grammar are a greedy list
/// that would swallow `config show` as two files, so it is kept out of here.
#[derive(Parser, Debug)]
struct CommandLine<C: Subcommand> {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: C,
}

/// Run a program to its exit code.
pub fn main<P: Program>() -> ExitCode {
    let invocation = Invocation::from_env(P::TOOL);
    // Errors must come out in the right format even when parsing fails, so
    // they go through a reporter that does not depend on the parse.
    let early = OutputArgs::scan(&invocation)
        .reporter(&invocation, false)
        .unwrap_or_default();
    report_panics(&early, &invocation);

    let Err(problem) = run::<P>(&invocation, &early) else {
        return ExitCode::SUCCESS;
    };
    // The work has failed already; that is what the user needs to know.
    let _ = early.flush();
    // Like GNU cp, declining a question is silent for the person who did it.
    if problem.code != DECLINED || early.is_machine() {
        early.problem(&problem);
    }
    ExitCode::from(problem.exit_code)
}

fn run<P: Program>(invocation: &Invocation, early: &Reporter) -> Result<(), Problem> {
    let from_cli = |error| Problem::from_cli(&error, invocation);
    if let Some(name) = leading_command::<P>(invocation) {
        let parsed = CommandLine::<P::Command>::command()
            .name(P::TOOL)
            .disable_help_subcommand(true)
            .try_get_matches_from(invocation.argv())
            .and_then(|matches| CommandLine::<P::Command>::from_arg_matches(&matches));
        let result = match parsed {
            Ok(line) => {
                let reporter = line
                    .output
                    .reporter(invocation, false)
                    .map_err(from_cli)?
                    .sharing_look(early);
                // A broken configuration is for the command itself to report.
                let config = load_config().unwrap_or_default();
                reporter.configure(&Preferences::from(&config));
                warn_about_explore(&line.output, &reporter);
                P::run_command(line.command, &reporter)
            }
            Err(error) => parser_message(&error, invocation, early),
        };
        return result.map_err(|mut problem| {
            // `copy schema backup/` may mean a file of that name.
            if problem.exit_code == 2 && Path::new(&name).exists() {
                problem.hint = invocation.with_path_prefix(&name);
            }
            problem
        });
    }

    let program = match P::try_parse_from(invocation.argv()) {
        Ok(program) => program,
        Err(error) => return parser_message(&error, invocation, early),
    };
    let reporter = program
        .output()
        .reporter(invocation, program.is_dry_run())
        .map_err(from_cli)?
        .sharing_look(early);
    reporter
        .check_fields(&[&ACTION_FIELDS, P::TOTALS, &["actions"]].concat())
        .map_err(from_cli)?;
    warn_about_explore(program.output(), &reporter);

    let abort = Arc::new(AtomicBool::new(false));
    let signal = watch_signals(&abort).map_err(|error| from_cli(error.into()))?;
    match program.run(&reporter, abort.clone()) {
        Ok(()) => reporter.finish(),
        Err(_) if abort.load(Ordering::Relaxed) => Err(Problem::interrupted(
            signal.load(Ordering::Relaxed),
            invocation,
        )),
        Err(error) => Err(from_cli(error)),
    }
}

/// The subcommand that `invocation` starts with, if any. Only options that
/// choose the output format may come before it; after anything else, a word
/// such as `schema` is a file name.
fn leading_command<P: Program>(invocation: &Invocation) -> Option<String> {
    // A word that is not UTF-8 is a file name, and ends the search.
    let mut words = invocation.args.iter().map(|word| word.to_str());
    let first = loop {
        let word = words.next()??;
        match word {
            "--json" | "--no-color" | "--accessible" | "--no-accessible" => {}
            "--format" | "--fields" | "--color" | "--theme" => {
                words.next();
            }
            _ if ["--format=", "--fields=", "--color=", "--theme="]
                .iter()
                .any(|option| word.starts_with(option)) => {}
            _ => break word,
        }
    };
    P::command()
        .get_subcommands()
        .any(|command| command.get_name() == first)
        .then(|| first.to_string())
}

/// Print `--help` or `--version`, which the parser reports as errors, or turn a
/// real usage error into a problem.
fn parser_message(
    error: &clap::Error,
    invocation: &Invocation,
    reporter: &Reporter,
) -> Result<(), Problem> {
    match error.kind() {
        ErrorKind::DisplayVersion if reporter.is_machine() => reporter.version(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            let text = error.render();
            if reporter.color_stdout() {
                reporter.text(&text.ansi().to_string());
            } else {
                reporter.text(&text.to_string());
            }
            reporter.flush()
        }
        _ => Err(Problem::from_clap(error, invocation)),
    }
}

fn warn_about_explore(output: &OutputArgs, reporter: &Reporter) {
    if output.format == Some(Format::Explore) {
        reporter.message(
            Severity::Warn,
            "TUI_FALLBACK",
            "there is no interactive view; using json",
            None,
        );
    }
}

/// Set `abort` when the user or the system asks the program to stop, and stop at
/// once when asked again. Returns
/// the place where the number of that signal is stored.
fn watch_signals(abort: &Arc<AtomicBool>) -> std::io::Result<Arc<AtomicI32>> {
    let received = Arc::new(AtomicI32::new(SIGINT));
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    std::thread::spawn({
        let received = received.clone();
        let abort = abort.clone();
        move || {
            for signal in signals.forever() {
                // Asked twice: the first time did not help, because a system
                // call is waiting for a device or another program.
                if abort.load(Ordering::Relaxed) {
                    std::process::exit(128 + signal);
                }
                received.store(signal, Ordering::Relaxed);
                abort.store(true, Ordering::Relaxed);
            }
        }
    });
    Ok(received)
}

/// A panic is a bug, but it still gets an exit code and a format that the
/// caller can handle.
fn report_panics(reporter: &Reporter, invocation: &Invocation) {
    let reporter = reporter.clone();
    let invocation = invocation.clone();
    std::panic::set_hook(Box::new(move |info| {
        let problem = Problem::internal(&info.to_string(), &invocation);
        reporter.problem(&problem);
        std::process::exit(problem.exit_code.into());
    }));
}
