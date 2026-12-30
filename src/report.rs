// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything the programs print, except the overwrite question.
//!
//! stdout carries the result: the `-v` or `--dry-run` lines, or one
//! machine-readable document. stderr carries severity-tagged messages.

// Implements: CPY-SRS-042, CPY-SRS-045, CPY-SRS-048, CPY-SRS-049, CPY-SRS-053
// Implements: CPY-SRS-055

use crate::appearance::{Appearance, Preferences, Role};
use crate::cli::introspect::{HOMEPAGE, MAINTAINER};
use crate::cli::invocation::Invocation;
use crate::cli::output::Format;
use crate::error::CliError;
use crate::problem::Problem;
use indicatif::MultiProgress;
use serde_json::{Map, Value, json};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

/// How serious a message is, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Ok,
    Warn,
    Error,
}

impl Severity {
    fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }

    fn role(self) -> Role {
        match self {
            Self::Info => Role::Structure,
            Self::Ok => Role::Success,
            Self::Warn => Role::Warning,
            Self::Error => Role::Error,
        }
    }
}

/// What was, or would be, done to one destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    CopyAttributes,
    CreateDirectory,
    CreateFifo,
    Symlink,
    HardLink,
    Rename,
    /// A move across filesystems, or one that leaves excluded files behind.
    CopyAndRemove,
}

impl Action {
    pub const NAMES: [&str; 8] = [
        "copy",
        "copy_attributes",
        "create_directory",
        "create_fifo",
        "symlink",
        "hard_link",
        "rename",
        "copy_and_remove",
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Copy => Self::NAMES[0],
            Self::CopyAttributes => Self::NAMES[1],
            Self::CreateDirectory => Self::NAMES[2],
            Self::CreateFifo => Self::NAMES[3],
            Self::Symlink => Self::NAMES[4],
            Self::HardLink => Self::NAMES[5],
            Self::Rename => Self::NAMES[6],
            Self::CopyAndRemove => Self::NAMES[7],
        }
    }
}

/// One entry of the result.
#[derive(Debug)]
pub struct Record<'a> {
    pub action: Action,
    /// Absent for a parent directory that has no counterpart in the source.
    pub source: Option<&'a Path>,
    pub destination: &'a Path,
    pub bytes: Option<u64>,
    pub overwrites: bool,
}

/// Names of the fields of one action, in output order.
pub const ACTION_FIELDS: [&str; 5] = ["action", "source", "destination", "bytes", "overwrites"];

/// Names of the totals of a copy, in output order.
pub const COPY_TOTALS: [&str; 7] = [
    "summary",
    "files",
    "directories",
    "links",
    "bytes_total",
    "overwritten",
    "skipped",
];

/// Names of the totals of a move, in output order.
pub const MOVE_TOTALS: [&str; 4] = ["summary", "moved", "overwritten", "skipped"];

#[derive(Debug, Default)]
struct Log {
    actions: Vec<Value>,
    files: u64,
    directories: u64,
    links: u64,
    bytes: u64,
    overwritten: u64,
    skipped: u64,
}

/// Settled output options.
#[derive(Debug)]
pub struct Settings {
    pub invocation: Invocation,
    /// `None` is plain text.
    pub format: Option<Format>,
    /// Messages below this severity are not printed.
    pub floor: Severity,
    pub verbose: bool,
    pub print0: bool,
    pub dry_run: bool,
    pub fields: Option<Vec<String>>,
    pub color_stdout: bool,
    pub color_stderr: bool,
    pub stdout_is_terminal: bool,
    pub stderr_is_terminal: bool,
    /// Theme and accessible mode as the command line asks for them.
    pub look: Preferences,
}

#[derive(Debug)]
struct Shared {
    settings: Settings,
    log: Mutex<Log>,
    /// Writing to stdout failed, for example because the reader went away. The
    /// work goes on, and the failure is reported at the end.
    stdout_failed: AtomicBool,
}

/// Prints results and messages. Clones share one log.
#[derive(Debug, Clone)]
pub struct Reporter {
    shared: Arc<Shared>,
    /// Settled once, when the configuration is known or a message needs it.
    look: Arc<OnceLock<Appearance>>,
    keeps_records: bool,
}

impl Default for Reporter {
    /// Plain text, without a list of actions.
    fn default() -> Self {
        Self::new(Settings {
            invocation: Invocation {
                tool: "copy",
                args: Vec::new(),
            },
            format: None,
            floor: Severity::Ok,
            verbose: false,
            print0: false,
            dry_run: false,
            fields: None,
            color_stdout: false,
            color_stderr: false,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
            look: Preferences::default(),
        })
    }
}

impl Reporter {
    pub fn new(settings: Settings) -> Self {
        Self {
            shared: Arc::new(Shared {
                settings,
                log: Mutex::default(),
                stdout_failed: AtomicBool::new(false),
            }),
            look: Arc::default(),
            keeps_records: true,
        }
    }

    /// Use the same look as `other`, whichever of the two settles it first.
    pub fn sharing_look(mut self, other: &Self) -> Self {
        self.look = other.look.clone();
        self
    }

    /// Settle theme and accessible mode now that the configuration is known,
    /// and report them as `--verbose` asks. Where nothing shows them, as in a
    /// pipe, there is nothing to report, and `-v` prints what `cp -v` does.
    pub fn configure(&self, config: &Preferences) {
        let settings = self.settings();
        let has_look = settings.color_stdout
            || settings.color_stderr
            || settings.stdout_is_terminal
            || settings.stderr_is_terminal
            || settings.look != Preferences::default();
        if self.is_machine() || !has_look {
            return;
        }
        let look = self
            .look
            .get_or_init(|| Appearance::detect(&settings.look, config));
        for warning in look.warnings() {
            self.message(Severity::Warn, "THEME_IGNORED", warning, None);
        }
        self.message(Severity::Info, "APPEARANCE", look.description(), None);
    }

    fn look(&self) -> &Appearance {
        self.look
            .get_or_init(|| Appearance::detect(&self.settings().look, &Preferences::default()))
    }

    /// Whether stderr is read aloud, so that it needs plain lines.
    pub fn is_accessible(&self) -> bool {
        self.speaks(self.settings().stderr_is_terminal)
    }

    /// Output that a script reads keeps its format, unless accessible mode was
    /// asked for on the command line.
    fn speaks(&self, is_terminal: bool) -> bool {
        if self.is_machine() {
            return false;
        }
        let look = self.look();
        look.is_accessible() && (is_terminal || look.is_accessible_by_flag())
    }

    /// `text` for stdout, in the color of `role` if stdout has colors.
    pub fn painted(&self, role: Role, text: &str) -> String {
        self.painted_if(self.settings().color_stdout, role, text)
    }

    /// `text` for stderr, in the color of `role` if stderr has colors.
    pub fn painted_stderr(&self, role: Role, text: &str) -> String {
        self.painted_if(self.settings().color_stderr, role, text)
    }

    fn painted_if(&self, has_color: bool, role: Role, text: &str) -> String {
        if has_color {
            self.look().paint(role, text)
        } else {
            text.to_string()
        }
    }

    /// The same reporter for a step inside a larger action: messages still
    /// appear, but the single files are not part of the result.
    pub fn without_records(&self) -> Self {
        Self {
            keeps_records: false,
            ..self.clone()
        }
    }

    pub fn invocation(&self) -> &Invocation {
        &self.settings().invocation
    }

    fn settings(&self) -> &Settings {
        &self.shared.settings
    }

    fn log(&self) -> MutexGuard<'_, Log> {
        // The log is plain counters, so it stays usable after a panic.
        self.shared
            .log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_machine(&self) -> bool {
        self.settings().format.is_some()
    }

    pub fn is_dry_run(&self) -> bool {
        self.settings().dry_run
    }

    pub fn color_stdout(&self) -> bool {
        self.settings().color_stdout
    }

    pub fn color_stderr(&self) -> bool {
        self.settings().color_stderr
    }

    pub fn draws_progress(&self) -> bool {
        !self.is_machine() && self.settings().floor < Severity::Error
    }

    /// Refuse `--print0` for a result that is not a list of paths.
    ///
    /// # Errors
    /// A [`Problem`] when the option was given.
    pub fn refuse_print0(&self) -> Result<(), Problem> {
        if !self.settings().print0 {
            return Ok(());
        }
        let message = "`--print0` is only for output that lists paths".to_string();
        let error = CliError::Validation(message);
        Err(Problem::from_cli(&error, self.invocation()))
    }

    /// Print one path as the whole result.
    pub fn path(&self, path: &Path) {
        if self.settings().print0 {
            let mut bytes = path.as_os_str().as_encoded_bytes().to_vec();
            bytes.push(0);
            self.write(&bytes, None);
        } else {
            let path = self.painted(Role::Structure, &printable(path));
            self.text(&format!("{path}\n"));
        }
    }

    fn is_action_field(name: impl AsRef<str>) -> bool {
        ACTION_FIELDS.contains(&name.as_ref())
    }

    /// Single actions are listed when asked for; a tree of 100,000 files would
    /// otherwise turn every copy into megabytes of output.
    fn lists_actions(&self) -> bool {
        let settings = self.settings();
        settings.verbose
            || settings.dry_run
            || settings
                .fields
                .iter()
                .flatten()
                .any(|name| name == "actions" || Self::is_action_field(name))
    }

    /// Refuse `--fields` names that the command does not have, before any work.
    ///
    /// # Errors
    /// [`CliError::Validation`] naming the field.
    pub fn check_fields(&self, known: &[&str]) -> Result<(), CliError> {
        let Some(fields) = &self.settings().fields else {
            return Ok(());
        };
        if let Some(unknown) = fields.iter().find(|name| !known.contains(&name.as_str())) {
            return Err(CliError::Validation(format!(
                "unknown field `{unknown}`; the fields are {}",
                known.join(", ")
            )));
        }
        let is_listed = |name: &String| name == "actions" || Self::is_action_field(name);
        let is_flat = matches!(self.settings().format, Some(Format::Jsonl | Format::Csv));
        if is_flat && fields.iter().any(is_listed) && !fields.iter().all(is_listed) {
            return Err(CliError::Validation(
                "`--fields` cannot mix totals with the fields of single actions in this format"
                    .to_string(),
            ));
        }
        Ok(())
    }

    /// Record an action that was carried out, or in a dry run would be.
    /// `multi` is the progress display to step around, if one is active.
    pub fn record(&self, record: &Record<'_>, multi: Option<&MultiProgress>) {
        if !self.keeps_records {
            return;
        }
        let settings = self.settings();
        if settings.format.is_none() {
            if settings.print0 {
                let mut path = record.destination.as_os_str().as_encoded_bytes().to_vec();
                path.push(0);
                self.write(&path, multi);
            } else if (settings.verbose || settings.dry_run)
                && let Some(line) = text_line(
                    record,
                    settings.dry_run,
                    self.speaks(settings.stdout_is_terminal),
                )
            {
                self.write(line.as_bytes(), multi);
            }
            if !settings.dry_run {
                return;
            }
        }

        let entry = (settings.format.is_some() && self.lists_actions()).then(|| {
            json!({
                "action": record.action.name(),
                "source": record.source.map(Path::to_string_lossy),
                "destination": record.destination.to_string_lossy(),
                "bytes": record.bytes,
                "overwrites": record.overwrites,
            })
        });
        let mut log = self.log();
        log.actions.extend(entry);
        match record.action {
            Action::CreateDirectory => log.directories += 1,
            Action::Symlink | Action::HardLink => log.links += 1,
            _ => log.files += 1,
        }
        log.bytes = log.bytes.saturating_add(record.bytes.unwrap_or(0));
        log.overwritten += u64::from(record.overwrites);
    }

    /// Count files that were left alone, as `-n`, `-u` or `--resume` ask.
    pub fn skipped(&self, count: usize) {
        if self.keeps_records {
            self.log().skipped += count as u64;
        }
    }

    /// Print a message that is not an error.
    pub fn message(&self, severity: Severity, code: &str, message: &str, hint: Option<&str>) {
        let settings = self.settings();
        if severity < settings.floor {
            return;
        }
        if self.is_machine() {
            let mut body = Map::new();
            body.insert("severity".into(), severity.name().into());
            body.insert("code".into(), code.into());
            body.insert("message".into(), escaped(message).into());
            if let Some(hint) = hint {
                body.insert("hint".into(), hint.into());
            }
            body.insert("timestamp".into(), timestamp().into());
            body.insert("command".into(), settings.invocation.command_line().into());
            print_error_line(&json!({ "diagnostic": body }).to_string());
        } else {
            self.print_tagged(severity, message, &[], hint);
        }
    }

    /// Print an error. No option hides it.
    pub fn problem(&self, problem: &Problem) {
        if self.is_machine() {
            let mut body = Map::new();
            body.insert("code".into(), problem.code.into());
            body.insert("exit_code".into(), problem.exit_code.into());
            body.insert("message".into(), escaped(&problem.message).into());
            body.insert("hint".into(), problem.hint.clone().into());
            body.extend(*problem.extra.clone());
            body.insert("timestamp".into(), timestamp().into());
            body.insert(
                "command".into(),
                self.settings().invocation.command_line().into(),
            );
            print_error_line(&json!({ "error": body }).to_string());
        } else {
            self.print_tagged(
                Severity::Error,
                &problem.message,
                &problem.details,
                Some(&problem.hint),
            );
        }
    }

    fn print_tagged(
        &self,
        severity: Severity,
        message: &str,
        details: &[String],
        hint: Option<&str>,
    ) {
        let tag = format!("[{}]", severity.name().to_uppercase());
        let tag = self.painted_stderr(severity.role(), &tag);
        let mut text = format!("{tag} {}", escaped(message));
        for detail in details {
            text.push_str("\n  ");
            text.push_str(&escaped(detail));
        }
        if let Some(hint) = hint {
            text.push_str("\n  hint: ");
            text.push_str(&escaped(hint));
        }
        print_error_line(&text);
    }

    /// Print one line of progress on stderr.
    pub fn progress_line(&self, line: &str) {
        print_error_line(line);
    }

    /// Print lines of plain text on stdout.
    pub fn text(&self, text: &str) {
        self.write(text.as_bytes(), None);
    }

    fn write(&self, bytes: &[u8], multi: Option<&MultiProgress>) {
        let write = || io::stdout().lock().write_all(bytes);
        let result = match multi {
            Some(multi) => multi.suspend(write),
            None => write(),
        };
        if result.is_err() {
            self.shared.stdout_failed.store(true, Ordering::Relaxed);
        }
    }

    /// Print the result of a copy or move that worked.
    ///
    /// # Errors
    /// A [`Problem`] when stdout could not be written.
    pub fn finish(&self) -> Result<(), Problem> {
        let settings = self.settings();
        let log = std::mem::take(&mut *self.log());
        let summary = summary(&log, settings);
        if settings.dry_run {
            self.message(Severity::Ok, "DRY_RUN", &summary, None);
        }
        if settings.format.is_none() {
            return self.flush();
        }

        let mut data = Map::new();
        let lists_actions = self.lists_actions();
        if lists_actions {
            data.insert("actions".into(), Value::Array(log.actions));
        }
        data.insert("summary".into(), summary.into());
        if settings.invocation.tool == "move" {
            data.insert("moved".into(), log.files.into());
        } else {
            data.insert("files".into(), log.files.into());
            data.insert("directories".into(), log.directories.into());
            data.insert("links".into(), log.links.into());
            data.insert("bytes_total".into(), log.bytes.into());
        }
        data.insert("overwritten".into(), log.overwritten.into());
        data.insert("skipped".into(), log.skipped.into());

        if let Some(fields) = &settings.fields {
            if let Some(Value::Array(actions)) = data.get_mut("actions") {
                for action in actions.iter_mut().filter_map(Value::as_object_mut) {
                    if fields.iter().any(Self::is_action_field) {
                        action.retain(|name, _| fields.contains(name));
                    }
                }
            }
            data.retain(|name, _| {
                fields.contains(name)
                    || name == "actions" && fields.iter().any(Self::is_action_field)
            });
        }
        let is_flat = matches!(settings.format, Some(Format::Jsonl | Format::Csv));
        match data.shift_remove("actions") {
            Some(actions) if is_flat => self.print_document(actions, Some(self.metadata())),
            Some(actions) => {
                let mut with_actions = Map::from_iter([("actions".to_string(), actions)]);
                with_actions.append(&mut data);
                self.print_document(Value::Object(with_actions), Some(self.metadata()))
            }
            None => self.print_document(Value::Object(data), Some(self.metadata())),
        }
    }

    /// Print the result of a command that has a single record.
    ///
    /// # Errors
    /// A [`Problem`] for an unknown field, or when stdout could not be written.
    pub fn data(&self, data: Value) -> Result<(), Problem> {
        let data = self.select_fields(data)?;
        self.print_document(data, Some(self.metadata()))
    }

    /// Print a document that describes the program, which has no envelope.
    ///
    /// # Errors
    /// A [`Problem`] for an unknown field, or when stdout could not be written.
    pub fn bare_document(&self, document: Value) -> Result<(), Problem> {
        let document = self.select_fields(document)?;
        if self.is_machine() {
            return self.print_document(document, None);
        }
        self.refuse_print0()?;
        self.text(&format!("{document:#}\n"));
        self.flush()
    }

    fn select_fields(&self, mut data: Value) -> Result<Value, Problem> {
        if let (Some(fields), Value::Object(data)) = (&self.settings().fields, &mut data) {
            let known: Vec<_> = data.keys().map(String::as_str).collect();
            self.check_fields(&known)
                .map_err(|error| Problem::from_cli(&error, self.invocation()))?;
            data.retain(|name, _| fields.contains(name));
        }
        Ok(data)
    }

    /// Print the version for a program.
    ///
    /// # Errors
    /// A [`Problem`] when stdout could not be written.
    pub fn version(&self) -> Result<(), Problem> {
        let mut metadata = self.metadata();
        metadata["maintainer"] = MAINTAINER.into();
        metadata["website"] = HOMEPAGE.into();
        let data = json!({
            "version": env!("CARGO_PKG_VERSION"),
            "license": env!("CARGO_PKG_LICENSE"),
        });
        self.print_document(data, Some(metadata))
    }

    /// Print `data`, in an envelope if there is `metadata` for one.
    fn print_document(&self, data: Value, metadata: Option<Value>) -> Result<(), Problem> {
        let text = match self.settings().format {
            Some(Format::Csv) => {
                if let Some(metadata) = metadata
                    && self.settings().floor < Severity::Error
                {
                    print_error_line(&json!({ "metadata": metadata }).to_string());
                }
                csv(&data)
            }
            Some(Format::Jsonl) => match data {
                Value::Array(records) => records.iter().map(|r| format!("{r}\n")).collect(),
                record => format!("{record}\n"),
            },
            format => {
                let document = match metadata {
                    Some(metadata) => json!({ "metadata": metadata, "data": data }),
                    None => data,
                };
                if format == Some(Format::Yaml) {
                    let mut text = String::new();
                    yaml(&document, 0, &mut text);
                    text
                } else {
                    format!("{document}\n")
                }
            }
        };
        self.text(&text);
        self.flush()
    }

    fn metadata(&self) -> Value {
        let settings = self.settings();
        let mut metadata = json!({
            "tool": settings.invocation.tool,
            "version": env!("CARGO_PKG_VERSION"),
            "command": settings.invocation.command_line(),
            "timestamp": timestamp(),
        });
        if settings.dry_run {
            metadata["dry_run"] = true.into();
        }
        // Informational only: these never change the output.
        let known_agents = [
            ("CLAUDECODE", "claude-code"),
            ("CURSOR_AGENT", "cursor"),
            ("GEMINI_CLI", "gemini-cli"),
        ];
        if let Some((_, agent)) = known_agents
            .iter()
            .find(|(name, _)| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
        {
            metadata["tool_agent"] = (*agent).into();
        }
        metadata
    }

    /// Push out what is buffered and tell whether all output arrived.
    ///
    /// # Errors
    /// A [`Problem`] when stdout could not be written.
    pub fn flush(&self) -> Result<(), Problem> {
        let flushed = io::stdout().flush().is_ok();
        if flushed && !self.shared.stdout_failed.load(Ordering::Relaxed) {
            return Ok(());
        }
        Err(Problem::output_failed(self.settings().invocation.tool))
    }
}

/// `text` with control characters escaped, so that a file name can neither
/// forge nor hide output.
pub fn escaped(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            result.extend(c.escape_default());
        } else {
            result.push(c);
        }
    }
    result
}

/// Printable form of a path.
pub fn printable(path: &Path) -> String {
    escaped(&path.to_string_lossy())
}

/// The current time in ISO 8601 UTC, to the second.
fn timestamp() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// Failing to write to stderr cannot be reported anywhere, so it is ignored.
fn print_error_line(line: &str) {
    let _ = io::stderr()
        .lock()
        .write_all(format!("{line}\n").as_bytes());
}

/// The `-v` or `--dry-run` line of a record. A speech synthesizer reads an
/// arrow as "greater than", so `is_spoken` spells it out.
fn text_line(record: &Record<'_>, dry_run: bool, is_spoken: bool) -> Option<String> {
    let arrow = if is_spoken { "to" } else { "->" };
    let source = record.source.map(printable);
    let destination = printable(record.destination);
    if dry_run {
        let what = match record.action {
            Action::Copy => "copy",
            Action::CopyAttributes => "copy the attributes of",
            Action::CreateDirectory => return Some(format!("would create '{destination}'\n")),
            Action::CreateFifo => "recreate the pipe",
            Action::Symlink => "make a symbolic link for",
            Action::HardLink => "make a hard link for",
            Action::Rename => "rename",
            Action::CopyAndRemove => "copy, then remove,",
        };
        let note = if record.overwrites {
            " (overwrites)"
        } else {
            ""
        };
        return Some(format!(
            "would {what} '{}' {arrow} '{destination}'{note}\n",
            source?
        ));
    }
    let prefix = match record.action {
        Action::Rename | Action::CopyAndRemove => "renamed ",
        Action::Symlink | Action::HardLink if is_spoken => "linked ",
        _ if is_spoken => "copied ",
        _ => "",
    };
    Some(format!("{prefix}'{}' {arrow} '{destination}'\n", source?))
}

fn summary(log: &Log, settings: &Settings) -> String {
    let count = |number: u64, one: &str, many: &str| {
        format!("{number} {}", if number == 1 { one } else { many })
    };
    let mut text = if settings.invocation.tool == "move" {
        let verb = if settings.dry_run {
            "would move"
        } else {
            "moved"
        };
        format!("{verb} {}", count(log.files, "item", "items"))
    } else {
        let verb = if settings.dry_run {
            "would copy"
        } else {
            "copied"
        };
        let mut text = format!(
            "{verb} {} ({})",
            count(log.files, "file", "files"),
            count(log.bytes, "byte", "bytes")
        );
        if log.directories > 0 {
            text += &format!(
                ", creating {}",
                count(log.directories, "directory", "directories")
            );
        }
        if log.links > 0 {
            text += &format!(", making {}", count(log.links, "link", "links"));
        }
        text
    };
    if log.overwritten > 0 {
        text += &format!(", overwriting {}", log.overwritten);
    }
    if log.skipped > 0 {
        text += &format!(", skipping {}", log.skipped);
    }
    text
}

/// RFC 4180. One record per row; a nested value becomes JSON text.
fn csv(data: &Value) -> String {
    let single;
    let records = if let Value::Array(records) = data {
        records.as_slice()
    } else {
        single = [data.clone()];
        &single
    };
    let cell = |value: &Value| {
        let text = match value {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        if text.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text
        }
    };
    let mut rows = Vec::new();
    if records.is_empty() {
        rows.push(ACTION_FIELDS.join(","));
    }
    for record in records.iter().filter_map(Value::as_object) {
        if rows.is_empty() {
            rows.push(record.keys().cloned().collect::<Vec<_>>().join(","));
        }
        rows.push(record.values().map(cell).collect::<Vec<_>>().join(","));
    }
    rows.iter().map(|row| format!("{row}\r\n")).collect()
}

/// YAML 1.2 block style. Strings are written as JSON strings, which YAML reads
/// unchanged, so no value can be taken for another type.
fn yaml(value: &Value, indent: usize, out: &mut String) {
    let is_nested = |value: &Value| match value {
        Value::Object(map) => !map.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => false,
    };
    let pad = "  ".repeat(indent);
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (name, value) in map {
                let name = Value::from(name.as_str());
                if is_nested(value) {
                    out.push_str(&format!("{pad}{name}:\n"));
                    yaml(value, indent + 1, out);
                } else {
                    out.push_str(&format!("{pad}{name}: {value}\n"));
                }
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for item in items {
                if is_nested(item) {
                    out.push_str(&format!("{pad}-\n"));
                    yaml(item, indent + 1, out);
                } else {
                    out.push_str(&format!("{pad}- {item}\n"));
                }
            }
        }
        other => out.push_str(&format!("{pad}{other}\n")),
    }
}

/// Paths as JSON strings. Bytes that are not UTF-8 become U+FFFD, as in every
/// JSON output; `--print0` gives the exact bytes.
pub fn path_values(paths: &[PathBuf]) -> Value {
    paths.iter().map(|path| path.to_string_lossy()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_are_escaped() {
        assert_eq!(printable(Path::new("a\x1b[2K\nb")), r"a\u{1b}[2K\nb");
        assert_eq!(printable(Path::new("naïve file")), "naïve file");
    }

    #[test]
    fn csv_quotes_what_would_break_a_row() {
        let data = json!([{"a": "x,\"y\"", "b": null}, {"a": "two\nlines", "b": 3}]);
        assert_eq!(
            csv(&data),
            "a,b\r\n\"x,\"\"y\"\"\",\r\n\"two\nlines\",3\r\n"
        );
    }

    #[test]
    fn yaml_keeps_strings_apart_from_other_types() {
        let mut text = String::new();
        yaml(
            &json!({"a": "yes", "b": [{"c": 1}], "d": [], "e": null}),
            0,
            &mut text,
        );
        assert_eq!(
            text,
            "\"a\": \"yes\"\n\"b\":\n  -\n    \"c\": 1\n\"d\": []\n\"e\": null\n"
        );
    }
}
