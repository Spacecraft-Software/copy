// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Consent for replacing existing files.
//!
//! `copy` and `move` never replace an existing file unless the user answers
//! "yes" or gives `--yes` (PRD §5.1). For `copy`, every question is asked on the
//! finished plan, before anything is written, so declined files simply leave the
//! plan and the rest still copies in parallel.

// Implements: CPY-SRS-025, CPY-SRS-026, CPY-SRS-027, CPY-SRS-028, CPY-SRS-029
// Implements: CPY-SRS-030, CPY-SRS-031

use crate::cli::args::{BackupMode, CopyOptions};
use crate::cli::output::Operator;
use crate::error::{CopyError, CopyResult};
use crate::report::{Reporter, Severity, printable};
use crate::utility::backup::generate_backup_path;
use crate::utility::helper::{is_inode_of, same_dir_entry, same_file};
use crate::utility::preprocess::CopyPlan;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use std::collections::{HashMap, HashSet};
use std::io::{self, IsTerminal, Write};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How often a waiting prompt checks for Ctrl-C, in milliseconds. The signal
/// handler only sets a flag, so a plain blocking read would ignore it.
const ABORT_CHECK_MS: u16 = 100;

/// What to do when a file would be replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overwrite {
    /// Ask on the terminal.
    Ask,
    /// `--yes`: replace without asking.
    Allow,
    /// Nobody can be asked, so stop before anything changes.
    #[default]
    Refuse,
}

impl Overwrite {
    /// Settle the policy from the command line and the environment. `-i` wins
    /// over `--yes`, so that an alias holding `--yes` can still be told to ask.
    pub fn from_flags(yes: bool, interactive: bool) -> Self {
        if yes && !interactive {
            Self::Allow
        } else if can_ask() {
            Self::Ask
        } else {
            Self::Refuse
        }
    }
}

/// A person can answer only with a terminal on both ends of the prompt and no
/// agent or CI job in charge.
fn can_ask() -> bool {
    Operator::detect() == Operator::Person
        && io::stdin().is_terminal()
        && io::stderr().is_terminal()
}

/// The answers for a set of destinations.
#[derive(Debug, Default)]
pub struct Consent {
    approved: HashSet<PathBuf>,
    declined: HashSet<PathBuf>,
}

impl Consent {
    /// Settle every path in `occupied` according to `policy`.
    ///
    /// # Errors
    /// [`CopyError::NeedsConsent`] when nobody can be asked, or an
    /// interruption when the user aborts at a prompt.
    pub fn obtain(
        mut occupied: Vec<PathBuf>,
        policy: Overwrite,
        backup: Option<BackupMode>,
        abort: &AtomicBool,
        reporter: &Reporter,
    ) -> CopyResult<Self> {
        occupied.sort_unstable();
        occupied.dedup();
        let mut consent = Self::default();
        match policy {
            Overwrite::Allow => consent.approved.extend(occupied),
            Overwrite::Refuse if !occupied.is_empty() => {
                return Err(CopyError::NeedsConsent(occupied));
            }
            Overwrite::Refuse => {}
            Overwrite::Ask => {
                for path in occupied {
                    if ask(&path, backup, abort, reporter)? {
                        consent.approved.insert(path);
                    } else {
                        consent.declined.insert(path);
                    }
                }
            }
        }
        Ok(consent)
    }

    pub fn is_approved(&self, path: &Path) -> bool {
        self.approved.contains(path)
    }

    pub fn is_declined(&self, path: &Path) -> bool {
        self.declined.contains(path)
    }
}

/// Ask on stderr whether `path` may be replaced. Anything but "y" or "yes",
/// including a bare Enter and end of input, means no.
fn ask(
    path: &Path,
    backup: Option<BackupMode>,
    abort: &AtomicBool,
    reporter: &Reporter,
) -> CopyResult<bool> {
    // An older simple backup is replaced along with the file, so say so.
    let old_backup = match backup {
        Some(mode) if mode != BackupMode::None => Some(generate_backup_path(path, mode)?)
            .filter(|backup| backup.symlink_metadata().is_ok()),
        _ => None,
    };
    let choices = if reporter.is_accessible() {
        "Type y for yes. Press Enter for no:"
    } else {
        "[y/N]"
    };
    let question = match old_backup {
        Some(old) => format!(
            "overwrite '{}' and its older backup '{}'? {choices} ",
            printable(path),
            printable(&old)
        ),
        None => format!("overwrite '{}'? {choices} ", printable(path)),
    };
    // One write: in pieces, the echo of early typing could land in the middle.
    io::stderr().write_all(question.as_bytes())?;

    let stdin = io::stdin();
    loop {
        if abort.load(Ordering::Relaxed) {
            return Err(CopyError::interrupted());
        }
        let mut waiting = [PollFd::new(stdin.as_fd(), PollFlags::POLLIN)];
        match poll(&mut waiting, PollTimeout::from(ABORT_CHECK_MS)) {
            Ok(0) | Err(nix::errno::Errno::EINTR) => {}
            Ok(_) => break,
            Err(error) => return Err(CopyError::Io(error.into())),
        }
    }
    let mut answer = String::new();
    stdin.read_line(&mut answer)?;
    let answer = answer.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

/// What a task does to its destination.
#[derive(Debug, Clone, Copy)]
pub enum Action {
    Write,
    Symlink,
    HardLink,
    /// `--preserve=links`: whatever is there is removed, then linked.
    Relink,
    Fifo,
}

/// Whether carrying out the task would replace something at `destination`.
/// Cases that the copy engine refuses by itself are left to it, because its
/// error is more useful than a question about `--yes`.
fn replaces(source: &Path, destination: &Path, action: Action, options: &CopyOptions) -> bool {
    use std::os::unix::fs::FileTypeExt;

    let Ok(entry) = destination.symlink_metadata() else {
        return false;
    };
    if options.no_clobber {
        return true;
    }
    match action {
        // Only the attributes of the existing file change.
        Action::Write if options.attributes_only => false,
        Action::Write => {
            let removes_entry = options.remove_destination
                || options.force
                || options.backup.is_some_and(|mode| mode != BackupMode::None);
            if removes_entry {
                return true;
            }
            // Opened for writing, so a symlink is followed.
            let Ok(opened) = destination.metadata() else {
                return false; // Dangling symlink: refused by the engine.
            };
            let file_type = opened.file_type();
            // Writing to /dev/null or a pipe replaces nothing. A block device
            // is a disk, so that one does need consent.
            let is_stream =
                file_type.is_char_device() || file_type.is_fifo() || file_type.is_socket();
            !file_type.is_dir() && !is_stream && !same_file(source, destination)
        }
        _ if entry.is_dir() => false,
        Action::Relink => true,
        Action::Symlink => {
            !(same_dir_entry(source, destination)
                || is_inode_of(destination, source)
                || options.attributes_only && !options.remove_destination)
        }
        Action::HardLink => {
            let backs_up = options.backup.is_some_and(|mode| mode != BackupMode::None);
            (options.force || options.remove_destination || options.resume || backs_up)
                && !same_file(source, destination)
        }
        Action::Fifo => !options.attributes_only,
    }
}

/// The settled overwrite decisions for one copy.
#[derive(Debug)]
pub struct Settled {
    consent: Consent,
    /// A destination the user declined, if any.
    declined: Option<PathBuf>,
}

/// Ask about every destination in `plan` that would be replaced and drop the
/// tasks that may not run. Nothing has been written at this point.
pub fn settle(plan: &mut CopyPlan, options: &CopyOptions) -> CopyResult<Settled> {
    let mut settled = Settled {
        consent: Consent::default(),
        declined: None,
    };
    if !is_guarded(options) {
        return Ok(settled);
    }

    let occupied = occupied(plan, options);
    if options.no_clobber {
        // -n leaves existing files alone without a word, like GNU cp.
        plan.kept_files += occupied.len();
        settled.consent.declined.extend(occupied);
    } else {
        settled.consent = Consent::obtain(
            occupied,
            options.overwrite,
            options.backup,
            &options.abort,
            &options.reporter,
        )?;
        settled.declined = settled.consent.declined.iter().min().cloned();
    }
    plan.drop_destinations(&settled.consent.declined);
    Ok(settled)
}

/// Every destination in `plan` that carrying it out would replace.
pub fn occupied(plan: &CopyPlan, options: &CopyOptions) -> Vec<PathBuf> {
    let mut occupied = Vec::new();
    // Nothing can be occupied in a directory that does not exist yet, which
    // spares a fresh tree one lookup per file.
    let mut parents: HashMap<&Path, bool> = HashMap::new();
    for (source, destination, action) in tasks(plan, options) {
        let parent = destination.parent().unwrap_or(destination);
        let parent_exists = parent.as_os_str().is_empty()
            || *parents.entry(parent).or_insert_with(|| parent.exists());
        if parent_exists && replaces(source, destination, action, options) {
            occupied.push(destination.to_path_buf());
        }
    }
    occupied
}

/// In a dry run, say that the real run would not overwrite just like that.
pub fn announce(count: usize, policy: Overwrite, reporter: &Reporter) {
    if count == 0 || policy == Overwrite::Allow {
        return;
    }
    let files = if count == 1 { "file" } else { "files" };
    reporter.message(
        Severity::Warn,
        "NEEDS_YES",
        &format!(
            "the real run would ask before overwriting {count} existing {files}, or needs `--yes`"
        ),
        None,
    );
}

/// Whether existing files are protected at all.
fn is_guarded(options: &CopyOptions) -> bool {
    options.overwrite != Overwrite::Allow || options.no_clobber
}

fn tasks<'a>(
    plan: &'a CopyPlan,
    options: &CopyOptions,
) -> impl Iterator<Item = (&'a Path, &'a Path, Action)> {
    // Must match `CopyPlan::link_duplicate_inodes`, which later turns every
    // file but the first of a hard-linked group into a link to that first one.
    let keeps_links = options.preserve.links;
    let mut seen = HashSet::new();
    let files = plan.files.iter().map(move |t| {
        let is_repeat = keeps_links && t.inode_group.is_some_and(|group| !seen.insert(group));
        let action = if is_repeat {
            Action::Relink
        } else {
            Action::Write
        };
        (t.source.as_path(), t.destination.as_path(), action)
    });
    let symlinks = plan
        .symlinks
        .iter()
        .map(|t| (t.source.as_path(), t.destination.as_path(), Action::Symlink));
    let hardlinks = plan.hardlinks.iter().map(|t| {
        (
            t.source.as_path(),
            t.destination.as_path(),
            Action::HardLink,
        )
    });
    let fifos = plan
        .fifos
        .iter()
        .map(|t| (t.source.as_path(), t.destination.as_path(), Action::Fifo));
    files.chain(symlinks).chain(hardlinks).chain(fifos)
}

impl Settled {
    /// The result of a copy that otherwise worked: declining any file is
    /// silent but makes the exit status 1, like GNU cp.
    pub fn finish(self) -> CopyResult<()> {
        match self.declined {
            Some(path) => Err(CopyError::OverwriteDeclined(path)),
            None => Ok(()),
        }
    }

    /// Last check before a write: a file that appeared after the questions were
    /// asked was never agreed to. This narrows the race to a few system calls.
    /// Tells whether an existing file is about to be replaced.
    pub fn guard(
        &self,
        source: &Path,
        destination: &Path,
        action: Action,
        options: &CopyOptions,
    ) -> CopyResult<bool> {
        // With --yes only machine-readable output needs to know.
        if !is_guarded(options) && !options.reporter.is_machine() {
            return Ok(false);
        }
        let replaced = replaces(source, destination, action, options);
        if replaced && is_guarded(options) && !self.consent.is_approved(destination) {
            return Err(CopyError::refused(
                source,
                destination,
                io::ErrorKind::AlreadyExists,
                "a file appeared there during the copy; not overwritten",
            ));
        }
        Ok(replaced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn a_file_that_appears_after_the_questions_is_not_overwritten() {
        // Verifies: CPY-SRS-031
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("a");
        let destination = dir.path().join("b");
        fs::write(&source, "new").unwrap();
        let options = CopyOptions::none();
        let mut plan = CopyPlan::new();
        plan.add_file(source.clone(), destination.clone(), 3);

        let settled = settle(&mut plan, &options).unwrap();
        let guard = || settled.guard(&source, &destination, Action::Write, &options);
        assert!(guard().is_ok());
        fs::write(&destination, "someone else's").unwrap();
        assert!(guard().is_err());
    }
}
