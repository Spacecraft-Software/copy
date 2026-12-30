// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Errors as the user sees them: a stable code, an exit code and a command
//! that helps.

// Implements: CPY-SRS-046, CPY-SRS-047

use crate::cli::invocation::{Invocation, quoted};
use crate::error::{CliError, ConfigError, CopyError, PreserveError};
use crate::report::path_values;
use clap::error::{ContextKind, ContextValue, ErrorKind as ClapKind};
use serde_json::{Map, Value, json};
use std::io::ErrorKind;
use std::path::Path;

/// The error code for a question that was answered with no.
pub const DECLINED: &str = "DECLINED";

/// Every error code with its exit code, for `schema`.
pub const ERROR_CODES: [(&str, u8, &str); 12] = [
    ("INVALID_ARGUMENT", 2, "an argument cannot be used"),
    (
        "MISSING_ARGUMENT",
        2,
        "an argument is missing, or files would be overwritten without --yes",
    ),
    ("INVALID_CONFIG", 2, "a configuration file cannot be read"),
    ("NOT_FOUND", 3, "a file or directory does not exist"),
    ("PERMISSION_DENIED", 4, "the system refused access"),
    (
        "CONFLICT",
        5,
        "something at the destination is in the way and cannot be replaced",
    ),
    (DECLINED, 1, "the user answered no to an overwrite question"),
    ("STORAGE_FULL", 1, "no space or quota is left"),
    (
        "UNSUPPORTED",
        1,
        "the file type or filesystem does not allow it",
    ),
    ("IO_ERROR", 1, "another read or write failure"),
    ("INTERNAL_ERROR", 1, "a bug in the program"),
    ("INTERRUPTED", 130, "stopped by a signal; 143 for SIGTERM"),
];

/// Every exit code, for `schema`.
pub const EXIT_CODES: [(&str, &str); 8] = [
    ("0", "SUCCESS: everything was done, or skipped as asked"),
    (
        "1",
        "GENERAL_FAILURE: something failed, or the user declined to replace a file; other files may have been written",
    ),
    ("2", "USAGE_ERROR: change the command; nothing was changed"),
    ("3", "NOT_FOUND: a file or directory does not exist"),
    ("4", "PERMISSION_DENIED: the system refused access"),
    ("5", "CONFLICT: something at the destination is in the way"),
    ("130", "INTERRUPTED: stopped by Ctrl-C"),
    ("143", "INTERRUPTED: stopped by SIGTERM"),
];

/// Codes of messages that are not errors, for `schema`.
pub const MESSAGE_CODES: [(&str, &str); 11] = [
    ("DEFAULTS", "there is no configuration file"),
    ("TUI_FALLBACK", "--format explore was replaced by json"),
    ("DRY_RUN", "what the dry run found"),
    ("NEEDS_YES", "the real run would need --yes"),
    ("ALREADY_COPIED", "files that --resume left alone"),
    ("KEPT", "a file that -n or -u left alone"),
    ("LINKS_CREATED", "how many links were made"),
    (
        "HARD_LINKS",
        "other names of a replaced file that keep the old content",
    ),
    ("SPECIAL_FILE", "a socket or device node was left out"),
    ("INCOMPLETE", "what an interrupted copy had reached"),
    (
        "CLEANUP",
        "an incomplete or temporary file was, or could not be, removed",
    ),
];

/// Files named one by one in an error for a person.
const SHOWN: usize = 5;
/// Files named one by one in a machine-readable error.
const LISTED: usize = 20;

#[derive(Debug, Clone)]
pub struct Problem {
    pub code: &'static str,
    pub exit_code: u8,
    pub message: String,
    /// More lines for a person. Machine output has them in `extra`.
    pub details: Vec<String>,
    /// A command that resolves or explains the problem.
    pub hint: String,
    /// Boxed to keep the error type small.
    pub extra: Box<Map<String, Value>>,
}

/// The error code and exit code for a failed system call.
fn classify(kind: ErrorKind) -> (&'static str, u8) {
    match kind {
        ErrorKind::NotFound => ("NOT_FOUND", 3),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => ("PERMISSION_DENIED", 4),
        ErrorKind::AlreadyExists
        | ErrorKind::DirectoryNotEmpty
        | ErrorKind::IsADirectory
        | ErrorKind::NotADirectory => ("CONFLICT", 5),
        ErrorKind::InvalidInput => ("INVALID_ARGUMENT", 2),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => ("STORAGE_FULL", 1),
        ErrorKind::Unsupported => ("UNSUPPORTED", 1),
        ErrorKind::Interrupted => ("INTERRUPTED", 130),
        _ => ("IO_ERROR", 1),
    }
}

/// `path` as a shell argument that cannot be taken for an option.
fn operand(path: &Path) -> String {
    let word = quoted(path.as_os_str());
    if word.starts_with('-') {
        format!("./{word}")
    } else {
        word
    }
}

impl Problem {
    fn new(code: &'static str, exit_code: u8, message: String, hint: String) -> Self {
        Self {
            code,
            exit_code,
            message,
            details: Vec::new(),
            hint,
            extra: Box::default(),
        }
    }

    pub fn from_copy(error: &CopyError, invocation: &Invocation) -> Self {
        let (code, exit_code) = classify(error.kind());
        let hint = copy_hint(error, code, invocation);
        let mut problem = Self::new(code, exit_code, error.to_string(), hint);
        match error {
            CopyError::NeedsConsent(paths) => {
                problem.code = "MISSING_ARGUMENT";
                problem.exit_code = 2;
                problem.details = shown(paths.len(), paths.iter().map(|p| p.display()));
                let listed = &paths[..paths.len().min(LISTED)];
                problem.extra.insert("paths".into(), path_values(listed));
                problem
                    .extra
                    .insert("path_count".into(), paths.len().into());
            }
            CopyError::OverwriteDeclined(_) => problem.code = DECLINED,
            CopyError::NeedsRecursive(_) => {
                (problem.code, problem.exit_code) = ("INVALID_ARGUMENT", 2);
            }
            CopyError::Several(errors) => {
                problem.details = shown(errors.len(), errors.iter());
                let listed = errors.iter().take(LISTED).map(|error| {
                    let (code, _) = classify(error.kind());
                    json!({ "code": code, "message": error.to_string() })
                });
                problem.extra.insert("failures".into(), listed.collect());
                problem
                    .extra
                    .insert("failure_count".into(), errors.len().into());
            }
            _ => {}
        }
        problem
    }

    pub fn from_cli(error: &CliError, invocation: &Invocation) -> Self {
        let tool = invocation.tool;
        let message = error.to_string();
        let help = format!("{tool} --help");
        match error {
            CliError::Copy(error) => Self::from_copy(error, invocation),
            CliError::Io(error) => {
                let (code, exit_code) = classify(error.kind());
                Self::new(code, exit_code, message, help)
            }
            CliError::File { path, error } => {
                let (code, exit_code) = classify(error.kind());
                let hint = format!("ls -ld {}", operand(path));
                Self::new(code, exit_code, message, hint)
            }
            CliError::Config(ConfigError::Read { path, error }) => {
                let (code, exit_code) = classify(error.kind());
                let hint = format!("ls -ld {}", operand(path));
                Self::new(code, exit_code, message, hint)
            }
            CliError::Config(ConfigError::Invalid { path, .. }) => {
                let hint = format!("cat {}", operand(path));
                Self::new("INVALID_CONFIG", 2, message, hint)
            }
            CliError::Config(_) => Self::new("INVALID_CONFIG", 2, message, help),
            CliError::MissingArgument(_) => Self::new("MISSING_ARGUMENT", 2, message, help),
            _ => Self::new("INVALID_ARGUMENT", 2, message, help),
        }
    }

    /// An error from the argument parser.
    pub fn from_clap(error: &clap::Error, invocation: &Invocation) -> Self {
        let help = format!("{} --help", invocation.tool);
        let code = match error.kind() {
            ClapKind::DisplayHelpOnMissingArgumentOrSubcommand | ClapKind::MissingSubcommand => {
                let message = "a subcommand is missing".to_string();
                return Self::new("MISSING_ARGUMENT", 2, message, help);
            }
            ClapKind::MissingRequiredArgument => "MISSING_ARGUMENT",
            _ => "INVALID_ARGUMENT",
        };
        // The first paragraph says what is wrong; tips and usage follow it.
        let text = error.render().to_string();
        let paragraph = text.split("\n\n").next().unwrap_or_default();
        let words: Vec<&str> = paragraph.split_whitespace().collect();
        let message = words.join(" ");
        let message = message.strip_prefix("error: ").unwrap_or(&message);
        let hint = match error.get(ContextKind::SuggestedArg) {
            Some(ContextValue::String(option)) => {
                format!("{} --help  # did you mean {option}?", invocation.tool)
            }
            _ => help,
        };
        Self::new(code, 2, message.to_string(), hint)
    }

    /// The program was stopped by `signal`.
    pub fn interrupted(signal: i32, invocation: &Invocation) -> Self {
        let (message, hint) = if invocation.tool == "copy" && !invocation.has("--resume") {
            (
                "interrupted; files that were finished stay, and `--resume` skips them",
                invocation.with_options("--resume"),
            )
        } else if invocation.tool == "copy" {
            (
                "interrupted; files that were finished stay, and `--resume` skips them",
                invocation.command_line(),
            )
        } else {
            (
                "interrupted; files already moved stay moved, and the others are still at the source",
                invocation.with_options("--dry-run"),
            )
        };
        let exit_code = u8::try_from(128 + signal).unwrap_or(130);
        Self::new("INTERRUPTED", exit_code, message.to_string(), hint)
    }

    /// The program panicked.
    pub fn internal(message: &str, invocation: &Invocation) -> Self {
        let hint = format!("{} --version", invocation.tool);
        Self::new(
            "INTERNAL_ERROR",
            1,
            format!("internal error, please report it: {message}"),
            hint,
        )
    }

    /// The result could not be written to stdout.
    pub fn output_failed(tool: &str) -> Self {
        Self::new(
            "IO_ERROR",
            1,
            "the files were handled, but the output could not be written".to_string(),
            format!("{tool} --help"),
        )
    }
}

fn shown<T: std::fmt::Display>(count: usize, items: impl Iterator<Item = T>) -> Vec<String> {
    let mut lines: Vec<String> = items.take(SHOWN).map(|item| item.to_string()).collect();
    if count > SHOWN {
        lines.push(format!("... and {} more", count - SHOWN));
    }
    lines
}

fn copy_hint(error: &CopyError, code: &str, invocation: &Invocation) -> String {
    let help = format!("{} --help", invocation.tool);
    // Never suggest `--yes`: an agent may run a hint without asking anyone.
    let dry_run = if invocation.has("--dry-run") {
        help.clone()
    } else {
        invocation.with_options("--dry-run")
    };
    match error {
        CopyError::NeedsConsent(_) => return dry_run,
        CopyError::NeedsRecursive(_) => {
            let is_dry_run = invocation.has("--dry-run");
            return invocation.with_options(if is_dry_run { "-r" } else { "-r --dry-run" });
        }
        CopyError::Several(errors) => {
            return errors.first().map_or(help, |first| {
                copy_hint(first, classify(first.kind()).0, invocation)
            });
        }
        CopyError::PreserveFailed(PreserveError::UnsupportedAttribute(_)) => return help,
        CopyError::AccessLost { .. } => {
            return invocation.with_options("--dry-run --remove-destination");
        }
        _ => {}
    }
    let paths = error.paths();
    let here = |path: &Path| match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => operand(parent),
        _ => ".".to_string(),
    };
    match (code, paths) {
        ("NOT_FOUND", Some((source, destination))) => {
            let missing = if source.symlink_metadata().is_err() {
                source
            } else {
                destination
            };
            format!("ls -la {}", here(missing))
        }
        ("PERMISSION_DENIED", Some((source, destination))) => {
            format!(
                "ls -ld {} {}",
                operand(source),
                if destination.symlink_metadata().is_ok() {
                    operand(destination)
                } else {
                    here(destination)
                }
            )
        }
        ("CONFLICT", Some((_, destination))) => format!("ls -ld {}", operand(destination)),
        ("STORAGE_FULL", Some((_, destination))) => format!("df -h {}", here(destination)),
        ("INVALID_ARGUMENT", _) => help,
        _ => dry_run,
    }
}
