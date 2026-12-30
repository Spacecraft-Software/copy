// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The output options that every command shares, and how they are settled.

// Implements: CPY-SRS-032, CPY-SRS-043, CPY-SRS-044, CPY-SRS-051, CPY-SRS-054

use crate::appearance::Preferences;
use crate::cli::invocation::Invocation;
use crate::error::{CliError, CliResult};
use crate::report::{Reporter, Settings, Severity};
use clap::{Args, ValueEnum};
use std::io::{self, IsTerminal};

/// A machine-readable output format. Plain text is the absence of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Json,
    Jsonl,
    Yaml,
    Csv,
    /// Interactive view. There is none, so this falls back to `json`.
    Explore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorWhen {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, Default, Args)]
#[command(next_help_heading = "Output Options")]
pub struct OutputArgs {
    #[arg(long, global = true, help = "same as --format json")]
    pub json: bool,

    #[arg(
        long,
        global = true,
        value_name = "FORMAT",
        help = "print the result in a machine-readable format"
    )]
    pub format: Option<Format>,

    #[arg(
        long,
        global = true,
        value_name = "NAME,...",
        value_delimiter = ',',
        help = "keep only these fields in machine-readable output"
    )]
    pub fields: Option<Vec<String>>,

    #[arg(short, long, global = true, help = "print errors only")]
    pub quiet: bool,

    #[arg(short, long, global = true, help = "explain what is being done")]
    pub verbose: bool,

    #[arg(
        long,
        global = true,
        value_name = "WHEN",
        help = "when to use color [default: auto]"
    )]
    pub color: Option<ColorWhen>,

    #[arg(long, global = true, help = "same as --color never")]
    pub no_color: bool,

    #[arg(
        long,
        global = true,
        help = "show times in ISO 8601 UTC (always the case)"
    )]
    pub absolute_time: bool,

    #[arg(
        short = '0',
        long,
        global = true,
        help = "print each destination path, ended by a NUL byte"
    )]
    pub print0: bool,

    #[arg(
        long,
        global = true,
        value_name = "NAME",
        help = "color theme, such as steelbore or tokyonight-light"
    )]
    pub theme: Option<String>,

    #[arg(
        long,
        global = true,
        overrides_with = "no_accessible",
        help = "output for screen readers: plain lines, no animation, high contrast"
    )]
    pub accessible: bool,

    #[arg(
        long,
        global = true,
        overrides_with = "accessible",
        help = "turn accessible output off, whatever the environment says"
    )]
    pub no_accessible: bool,
}

/// Whether an agent or a CI job runs this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Person,
    Agent,
    Ci,
}

impl Operator {
    /// Agent variables count when set to any value: harnesses put their own
    /// name there. `CI` carries a true or false value.
    pub fn detect() -> Self {
        let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        if is_set("AI_AGENT") || is_set("AGENT") {
            return Self::Agent;
        }
        let in_ci = std::env::var("CI")
            .is_ok_and(|value| !matches!(value.to_ascii_lowercase().as_str(), "" | "0" | "false"));
        if in_ci { Self::Ci } else { Self::Person }
    }
}

impl OutputArgs {
    /// Settle the options against the environment.
    ///
    /// # Errors
    /// [`CliError::Validation`] for options that contradict each other.
    pub fn reporter(&self, invocation: &Invocation, dry_run: bool) -> CliResult<Reporter> {
        let conflict = |message: &str| Err(CliError::Validation(message.to_string()));
        if self.quiet && self.verbose {
            return conflict("`--quiet` and `--verbose` cannot be used together");
        }
        if self.json && self.format.is_some_and(|format| format != Format::Json) {
            return conflict("`--json` and another `--format` cannot be used together");
        }
        let explicit = self.format.or(self.json.then_some(Format::Json));
        if self.print0 && explicit.is_some() {
            return conflict("`--print0` and machine-readable output cannot be used together");
        }

        let operator = Operator::detect();
        let format = match explicit {
            None if self.print0 || operator == Operator::Person => None,
            None => Some(Format::Json),
            Some(Format::Explore) => Some(Format::Json),
            chosen => chosen,
        };
        if self.fields.is_some() && format.is_none() {
            return conflict("`--fields` needs `--json` or `--format`");
        }
        let floor = if self.quiet {
            Severity::Error
        } else if self.verbose {
            Severity::Info
        } else if operator == Operator::Agent {
            Severity::Warn
        } else {
            Severity::Ok
        };
        let when = if self.no_color {
            Some(ColorWhen::Never)
        } else {
            self.color
        };
        let stdout_is_terminal = io::stdout().is_terminal();
        let stderr_is_terminal = io::stderr().is_terminal();
        Ok(Reporter::new(Settings {
            invocation: invocation.clone(),
            format,
            floor,
            verbose: self.verbose,
            print0: self.print0,
            dry_run,
            fields: self.fields.clone(),
            color_stdout: uses_color(when, format, operator, stdout_is_terminal),
            color_stderr: uses_color(when, format, operator, stderr_is_terminal),
            stdout_is_terminal,
            stderr_is_terminal,
            look: Preferences {
                theme: self.theme.clone(),
                accessible: (self.accessible || self.no_accessible).then_some(self.accessible),
            },
        }))
    }

    /// The options as far as they can be read before, or without, a successful
    /// parse, so that a usage error comes out in the format that was asked for.
    pub fn scan(invocation: &Invocation) -> Self {
        let mut found = Self::default();
        let mut words = invocation
            .args
            .iter()
            .map(|word| word.to_string_lossy())
            .take_while(|word| word != "--");
        while let Some(word) = words.next() {
            let (name, mut value) = match word.split_once('=') {
                Some((name, value)) => (name.to_string(), Some(value.to_string())),
                None => (word.to_string(), None),
            };
            if matches!(name.as_str(), "--format" | "--color" | "--theme") && value.is_none() {
                value = words.next().map(|next| next.to_string());
            }
            let value = value.unwrap_or_default();
            match name.as_str() {
                "--json" => found.json = true,
                "--print0" | "-0" => found.print0 = true,
                "--no-color" => found.no_color = true,
                "--theme" => found.theme = Some(value),
                "--accessible" | "--no-accessible" => {
                    found.accessible = name == "--accessible";
                    found.no_accessible = !found.accessible;
                }
                "--format" => found.format = Format::from_str(&value, false).ok(),
                "--color" => found.color = ColorWhen::from_str(&value, false).ok(),
                _ => {}
            }
        }
        // Whatever contradicts it is reported by the real parse.
        if found.format.is_some() {
            found.json = false;
        }
        if found.format.is_some() || found.json {
            found.print0 = false;
        }
        found
    }
}

/// The color precedence of the CLI Standard. Machine-readable output is never
/// colored, whatever was asked for.
fn uses_color(
    when: Option<ColorWhen>,
    format: Option<Format>,
    operator: Operator,
    is_terminal: bool,
) -> bool {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    let is_value = |name, wanted: &str| std::env::var_os(name).is_some_and(|v| v == wanted);
    if format.is_some() {
        return false;
    }
    match when {
        Some(ColorWhen::Always) => return true,
        Some(ColorWhen::Never) => return false,
        Some(ColorWhen::Auto) | None => {}
    }
    if operator != Operator::Person {
        return false;
    }
    if is_set("FORCE_COLOR") {
        return true;
    }
    is_terminal && !is_set("NO_COLOR") && !is_value("CLICOLOR", "0") && !is_value("TERM", "dumb")
}
