//! Move engine for the `move` binary.
//!
//! A move is "rename in place when possible, otherwise copy and delete the
//! source." `std::fs::rename` is attempted first — it is atomic and preserves
//! everything. When the rename cannot work atomically (the source and target
//! live on different filesystems, signalled by `EXDEV`) or when `--exclude`
//! means part of a directory must be left behind, the operation falls back to
//! the shared copy engine and then removes whatever was successfully copied.

// Implements: CPY-SRS-021, CPY-SRS-022, CPY-SRS-023, CPY-SRS-024, CPY-SRS-036
// Implements: CPY-SRS-037, CPY-SRS-038

use crate::cli::args::BackupMode;
use crate::cli::move_args::MoveOptions;
use crate::core::copy::copy;
use crate::error::{CopyError, CopyResult};
use crate::report::{Action, Record, Severity};
use crate::utility::backup::{create_backup, generate_backup_path};
use crate::utility::helper::{SAME_FILE, same_file};
use crate::utility::overwrite::{Consent, Overwrite, announce};
use crate::utility::preprocess::require_directory;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Disambiguates concurrent staging directories within a single process.
static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Refusal for a target that was free when the user was asked.
const APPEARED: &str = "a file appeared there during the move; not overwritten";

/// Refusal for `move x/f y/f dir`.
const JUST_MOVED: &str = "will not overwrite a file that was just moved there";

/// One source and where it goes.
#[derive(Debug)]
struct Planned {
    target: PathBuf,
    is_dir: bool,
    outcome: Outcome,
}

/// What stands at the target of a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Nothing there would be replaced.
    Free,
    /// Something there would be replaced, which needs consent.
    Replaces,
    /// `-n` or `-u` leaves the target alone.
    Skip,
}

/// Move a single `source` to `destination`, resolving "into directory" targets.
pub fn move_path(source: &Path, destination: &Path, options: &MoveOptions) -> CopyResult<()> {
    if options.reporter.is_dry_run() {
        return preview(&[source], destination, options);
    }
    let consent = obtain_consent(&[source], destination, options)?;
    if move_one(source, destination, options, &consent)? {
        Ok(())
    } else {
        Err(CopyError::OverwriteDeclined(source.to_path_buf()))
    }
}

/// Ask about every target that would be replaced, before anything is moved.
fn obtain_consent<P: AsRef<Path>>(
    sources: &[P],
    destination: &Path,
    options: &MoveOptions,
) -> CopyResult<Consent> {
    // A source that cannot be moved is reported when its turn comes.
    let occupied = sources
        .iter()
        .filter_map(|source| plan_move(source.as_ref(), destination, options).ok())
        .filter(|planned| planned.outcome == Outcome::Replaces)
        .map(|planned| planned.target)
        .collect();
    Consent::obtain(
        occupied,
        options.overwrite,
        options.backup,
        &options.abort,
        &options.reporter,
    )
}

fn plan_move(source: &Path, destination: &Path, options: &MoveOptions) -> CopyResult<Planned> {
    let source_metadata =
        std::fs::symlink_metadata(source).map_err(|error| CopyError::source(source, error))?;

    let target = resolve_target(source, destination);
    let is_dir = source_metadata.is_dir();

    // Checked before the overwrite policy: nothing may touch the target while
    // it might be, or contain, the source.
    refuse_overlap(source, &target, is_dir)?;

    let outcome = if !target_exists(&target) {
        Outcome::Free
    } else if options.no_clobber || options.update && !source_is_newer(source, &target)? {
        Outcome::Skip
    } else if is_replaced(&target, options) {
        Outcome::Replaces
    } else {
        Outcome::Free
    };
    Ok(Planned {
        target,
        is_dir,
        outcome,
    })
}

/// Whether a move would replace what is at `target`. `rename(2)` never replaces
/// a directory that holds anything, but `--backup` would move it aside.
fn is_replaced(target: &Path, options: &MoveOptions) -> bool {
    let backs_up = options.backup.is_some_and(|mode| mode != BackupMode::None);
    std::fs::symlink_metadata(target).is_ok_and(|found| !found.is_dir() || backs_up)
}

/// Move one source. Returns `false` when the user declined to replace its target.
fn move_one(
    source: &Path,
    destination: &Path,
    options: &MoveOptions,
    consent: &Consent,
) -> CopyResult<bool> {
    // Planned again, because moving earlier sources or waiting for an answer
    // may have changed what is there.
    let Planned {
        target,
        is_dir,
        outcome,
    } = plan_move(source, destination, options)?;
    match outcome {
        Outcome::Free => {}
        Outcome::Skip => {
            report_kept(options, &target);
            return Ok(true);
        }
        Outcome::Replaces if consent.is_declined(&target) => return Ok(false),
        Outcome::Replaces
            if options.overwrite != Overwrite::Allow && !consent.is_approved(&target) =>
        {
            return Err(conflict(source, &target, APPEARED));
        }
        Outcome::Replaces => {
            if let Some(mode) = options.backup
                && mode != BackupMode::None
            {
                let backup_path = generate_backup_path(&target, mode)?;
                // `move --backup=simple d~ d` would rename `d` over the source.
                if same_file(source, &backup_path) {
                    return Err(conflict(
                        source,
                        &target,
                        "backing up the destination would destroy the source",
                    ));
                }
                create_backup(&target, &backup_path)?;
            }
        }
    }

    // Excludes can't be honored by an atomic rename of a whole directory, so a
    // directory move with excludes always takes the copy fallback.
    let may_replace = outcome == Outcome::Replaces;
    let force_fallback = is_dir && options.exclude_rules.is_some();

    if !force_fallback {
        match std::fs::rename(source, &target) {
            Ok(()) => {
                report_moved(options, Action::Rename, source, &target, may_replace);
                return Ok(true);
            }
            Err(error) if is_cross_device(&error) => {
                // Different filesystem: fall through to copy + delete.
            }
            Err(error) => {
                return Err(CopyError::from(error).at(source, &target));
            }
        }
    }

    move_via_copy(source, &target, is_dir, may_replace, options)?;
    Ok(true)
}

/// Move every `source` into the directory `destination`.
pub fn move_multiple(
    sources: Vec<PathBuf>,
    destination: PathBuf,
    options: &MoveOptions,
) -> CopyResult<()> {
    require_directory(&destination)?;
    if options.reporter.is_dry_run() {
        return preview(&sources, &destination, options);
    }

    let consent = obtain_consent(&sources, &destination, options)?;
    let mut declined = None;
    let mut errors = Vec::new();
    let mut moved_names = HashSet::new();
    for source in &sources {
        if options.abort.load(Ordering::Relaxed) {
            return Err(CopyError::interrupted());
        }
        // `move x/f y/f dir` must not overwrite the file it has just moved.
        let result = match source.file_name() {
            Some(name) if moved_names.contains(name) => {
                Err(conflict(source, &destination.join(name), JUST_MOVED))
            }
            // Moving a source can break the way to the destination, when that
            // leads through a symlink. A file would then be renamed onto the
            // destination itself, and the next one would replace it.
            _ => require_directory(&destination)
                .and_then(|()| move_one(source, &destination, options, &consent)),
        };
        match result {
            Ok(true) => moved_names.extend(source.file_name().map(OsStr::to_os_string)),
            Ok(false) => declined = Some(source.clone()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return Err(error),
            Err(error) => errors.push(error.at(source, &destination)),
        }
    }

    CopyError::all(errors, sources.len())?;
    match declined {
        Some(source) => Err(CopyError::OverwriteDeclined(source)),
        None => Ok(()),
    }
}

/// `--dry-run`: report every move without carrying it out.
fn preview<P: AsRef<Path>>(
    sources: &[P],
    destination: &Path,
    options: &MoveOptions,
) -> CopyResult<()> {
    let mut errors = Vec::new();
    let mut replaced = 0;
    let mut targets = HashSet::new();
    for source in sources.iter().map(AsRef::as_ref) {
        let planned = match plan_move(source, destination, options) {
            Ok(planned) if targets.contains(&planned.target) => {
                errors.push(conflict(source, &planned.target, JUST_MOVED));
                continue;
            }
            Ok(planned) => planned,
            Err(error) => {
                errors.push(error.at(source, destination));
                continue;
            }
        };
        if planned.outcome == Outcome::Skip {
            report_kept(options, &planned.target);
            continue;
        }
        let copies = planned.is_dir && options.exclude_rules.is_some()
            || is_on_other_device(source, &planned.target);
        let action = if copies {
            Action::CopyAndRemove
        } else {
            Action::Rename
        };
        let overwrites = planned.outcome == Outcome::Replaces;
        replaced += usize::from(overwrites);
        report_moved(options, action, source, &planned.target, overwrites);
        targets.insert(planned.target);
    }
    announce(replaced, options.overwrite, &options.reporter);
    CopyError::all(errors, sources.len())
}

fn is_on_other_device(source: &Path, target: &Path) -> bool {
    let parent = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    match (source.symlink_metadata(), parent.metadata()) {
        (Ok(from), Ok(to)) => from.dev() != to.dev(),
        _ => false,
    }
}

/// Cross-device / exclude fallback: copy the source into a staging directory on
/// the destination filesystem, rename the result into place, then remove the
/// source. Until that rename an existing target is untouched, and the rename
/// follows `rename(2)`: a non-empty directory is never replaced. The source is
/// left untouched if the copy fails or is interrupted.
fn move_via_copy(
    source: &Path,
    target: &Path,
    is_dir: bool,
    may_replace: bool,
    options: &MoveOptions,
) -> CopyResult<()> {
    // The copy engine skips sockets and device nodes, so removing the source
    // afterwards would lose them.
    refuse_special_files(source)?;

    let dest_parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = unique_staging_dir(dest_parent);
    std::fs::create_dir(&staging).map_err(|error| CopyError::path(dest_parent, error))?;

    let placed = place_via_staging(source, target, &staging, may_replace, options);
    // On success the staging directory is empty. On failure it holds only
    // copies, so a failed cleanup loses nothing and must not hide the cause.
    if let Err(error) = std::fs::remove_dir_all(&staging) {
        options.reporter.message(
            Severity::Warn,
            "CLEANUP",
            &format!(
                "the temporary directory `{}` could not be removed: {error}",
                staging.display()
            ),
            None,
        );
    }
    placed?;

    if is_dir {
        if options.exclude_rules.is_some() {
            // Excluded entries were never copied; delete only what reached the
            // target and prune directories that became empty, leaving the rest.
            remove_moved_sources(source, target)?;
        } else {
            std::fs::remove_dir_all(source).map_err(|error| source_kept(source, target, &error))?;
        }
    } else {
        std::fs::remove_file(source).map_err(|error| source_kept(source, target, &error))?;
    }

    report_moved(options, Action::CopyAndRemove, source, target, may_replace);
    Ok(())
}

/// Copy `source` into `staging` and rename the result to `target`.
fn place_via_staging(
    source: &Path,
    target: &Path,
    staging: &Path,
    may_replace: bool,
    options: &MoveOptions,
) -> CopyResult<()> {
    // `copy` nests the source under an existing directory (staging/name).
    copy(source, staging, &options.to_copy_options())?;
    let name = source
        .file_name()
        .ok_or_else(|| CopyError::InvalidSource(source.to_path_buf()))?;
    let staged = staging.join(name);

    // A user interrupt during the copy must not delete the source.
    if options.abort.load(Ordering::Relaxed) {
        return Err(CopyError::interrupted());
    }
    // With excludes, only entries that reached the target are removed later.
    // Without them the whole source goes, so prove that all of it arrived.
    if options.exclude_rules.is_none() {
        verify_copied(source, &staged)?;
    }

    // The copy may have taken long enough for a file to appear at the target.
    if !may_replace && is_replaced(target, options) {
        return Err(conflict(source, target, APPEARED));
    }
    std::fs::rename(&staged, target).map_err(|error| CopyError::from(error).at(source, target))
}

/// Fail unless every entry under `source` has a counterpart under `copied` of
/// the same type, and every regular file the same length.
fn verify_copied(source: &Path, copied: &Path) -> CopyResult<()> {
    let expected = std::fs::symlink_metadata(source).map_err(CopyError::Io)?;
    let matches = std::fs::symlink_metadata(copied).is_ok_and(|found| {
        found.file_type() == expected.file_type()
            && (!expected.is_file() || found.len() == expected.len())
    });
    if !matches {
        return Err(CopyError::refused(
            source,
            copied,
            io::ErrorKind::Other,
            "the copy is incomplete; source kept",
        ));
    }
    if expected.is_dir() {
        for entry in std::fs::read_dir(source).map_err(CopyError::Io)? {
            let entry = entry.map_err(CopyError::Io)?;
            verify_copied(&entry.path(), &copied.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Fail if `path` is, or contains, something other than a file, directory,
/// symlink or FIFO.
fn refuse_special_files(path: &Path) -> CopyResult<()> {
    use std::os::unix::fs::FileTypeExt;

    let file_type = std::fs::symlink_metadata(path)
        .map_err(CopyError::Io)?
        .file_type();
    if file_type.is_socket() || file_type.is_char_device() || file_type.is_block_device() {
        return Err(CopyError::path(
            path,
            io::Error::new(
                io::ErrorKind::Unsupported,
                "sockets and device nodes cannot be moved across filesystems",
            ),
        ));
    }
    if file_type.is_dir() {
        for entry in std::fs::read_dir(path).map_err(CopyError::Io)? {
            refuse_special_files(&entry.map_err(CopyError::Io)?.path())?;
        }
    }
    Ok(())
}

/// Refuse a move whose target is the source (also through a symlink or hard
/// link), lies inside it, or contains it.
fn refuse_overlap(source: &Path, target: &Path, is_dir: bool) -> CopyResult<()> {
    if source == target || same_file(source, target) {
        return Err(conflict(source, target, SAME_FILE));
    }
    if let (Some(from), Some(to)) = (entry_path(source), entry_path(target)) {
        if is_dir && to.starts_with(&from) {
            return Err(CopyError::refused(
                source,
                target,
                io::ErrorKind::InvalidInput,
                "cannot move a directory into itself",
            ));
        }
        if from.starts_with(&to) {
            return Err(conflict(
                source,
                target,
                "the destination contains the source",
            ));
        }
    }
    Ok(())
}

/// The path of a directory entry with its parent resolved, so that the entry
/// itself may be a symlink or not exist yet.
fn entry_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Some(parent.canonicalize().ok()?.join(name))
}

/// Refusal because of what is at the destination.
fn conflict(source: &Path, destination: &Path, reason: &str) -> CopyError {
    CopyError::refused(source, destination, io::ErrorKind::AlreadyExists, reason)
}

/// The copy is in place, but the source could not be removed.
fn source_kept(source: &Path, target: &Path, error: &io::Error) -> CopyError {
    CopyError::refused(
        source,
        target,
        error.kind(),
        format!("copied, but the source could not be removed: {error}"),
    )
}

fn unique_staging_dir(parent: &Path) -> PathBuf {
    let counter = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(
        ".copy-move-staging-{}-{}",
        std::process::id(),
        counter
    ))
}

/// Resolve the final target path, moving `source` *into* `destination` when the
/// destination is an existing directory.
fn resolve_target(source: &Path, destination: &Path) -> PathBuf {
    if destination.is_dir()
        && let Some(name) = source.file_name()
    {
        return destination.join(name);
    }
    destination.to_path_buf()
}

fn target_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn source_is_newer(source: &Path, target: &Path) -> CopyResult<bool> {
    let source_time = std::fs::metadata(source)
        .and_then(|metadata| metadata.modified())
        .map_err(CopyError::Io)?;
    let target_time = std::fs::metadata(target)
        .and_then(|metadata| metadata.modified())
        .map_err(CopyError::Io)?;
    Ok(source_time > target_time)
}

fn is_cross_device(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::EXDEV)
}

/// After an exclude-aware directory copy, delete the source entries that reached
/// the target (proof they were moved) and prune directories left empty, while
/// preserving excluded files that were never copied.
fn remove_moved_sources(source: &Path, target: &Path) -> CopyResult<()> {
    remove_copied_entries(source, target).map_err(CopyError::Io)?;
    if is_empty_dir(source).map_err(CopyError::Io)? {
        std::fs::remove_dir(source).map_err(CopyError::Io)?;
    }
    Ok(())
}

fn remove_copied_entries(src: &Path, tgt: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_child = entry.path();
        let tgt_child = tgt.join(entry.file_name());

        if file_type.is_dir() {
            remove_copied_entries(&src_child, &tgt_child)?;
            if is_empty_dir(&src_child)? {
                std::fs::remove_dir(&src_child)?;
            }
        } else if std::fs::symlink_metadata(&tgt_child).is_ok() {
            std::fs::remove_file(&src_child)?;
        }
    }
    Ok(())
}

fn is_empty_dir(path: &Path) -> io::Result<bool> {
    Ok(std::fs::read_dir(path)?.next().is_none())
}

fn report_moved(
    options: &MoveOptions,
    action: Action,
    source: &Path,
    target: &Path,
    overwrites: bool,
) {
    options.reporter.record(
        &Record {
            action,
            source: Some(source),
            destination: target,
            bytes: None,
            overwrites,
        },
        None,
    );
}

/// `-n` or `-u` left the target alone.
fn report_kept(options: &MoveOptions, target: &Path) {
    options.reporter.skipped(1);
    let message = format!("not overwriting `{}`", target.display());
    options
        .reporter
        .message(Severity::Info, "KEPT", &message, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::preserve::PreserveAttr;
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use tempfile::TempDir;

    fn options() -> MoveOptions {
        MoveOptions {
            look: crate::appearance::Preferences::default(),
            overwrite: Overwrite::Refuse,
            no_clobber: false,
            update: false,
            backup: None,
            reporter: crate::report::Reporter::default(),
            parallel: 1,
            reflink: None,
            preserve: PreserveAttr::none(),
            exclude_rules: None,
            abort: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn moves_a_file_by_rename() {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("a.txt");
        let target = dir.path().join("b.txt");
        fs::write(&source, b"data").unwrap();

        move_path(&source, &target, &options()).unwrap();

        assert!(!source.exists());
        assert_eq!(fs::read(&target).unwrap(), b"data");
    }

    #[test]
    fn moves_into_an_existing_directory() {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("a.txt");
        let dest_dir = dir.path().join("dest");
        fs::write(&source, b"data").unwrap();
        fs::create_dir(&dest_dir).unwrap();

        move_path(&source, &dest_dir, &options()).unwrap();

        assert!(!source.exists());
        assert_eq!(fs::read(dest_dir.join("a.txt")).unwrap(), b"data");
    }

    #[test]
    fn renames_a_directory() {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("src");
        let target = dir.path().join("dst");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("f.txt"), b"x").unwrap();

        move_path(&source, &target, &options()).unwrap();

        assert!(!source.exists());
        assert_eq!(fs::read(target.join("f.txt")).unwrap(), b"x");
    }

    #[test]
    fn no_clobber_keeps_existing_destination() {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("a.txt");
        let target = dir.path().join("b.txt");
        fs::write(&source, b"new").unwrap();
        fs::write(&target, b"old").unwrap();

        let mut opts = options();
        opts.no_clobber = true;
        move_path(&source, &target, &opts).unwrap();

        assert!(source.exists());
        assert_eq!(fs::read(&target).unwrap(), b"old");
    }

    #[test]
    fn copy_fallback_moves_a_file() {
        // Exercises the cross-device path directly (CI can't span filesystems).
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("a.txt");
        let target = dir.path().join("b.txt");
        fs::write(&source, b"payload").unwrap();

        move_via_copy(&source, &target, false, false, &options()).unwrap();

        assert!(!source.exists());
        assert_eq!(fs::read(&target).unwrap(), b"payload");
    }

    #[test]
    fn copy_fallback_moves_a_directory() {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("src");
        let target = dir.path().join("dst");
        fs::create_dir_all(source.join("sub")).unwrap();
        fs::write(source.join("sub/f.txt"), b"deep").unwrap();

        move_via_copy(&source, &target, true, false, &options()).unwrap();

        assert!(!source.exists());
        assert_eq!(fs::read(target.join("sub/f.txt")).unwrap(), b"deep");
    }

    #[test]
    fn copy_fallback_keeps_a_target_nobody_agreed_to_replace() {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("a.txt");
        let target = dir.path().join("b.txt");
        fs::write(&source, b"new").unwrap();
        fs::write(&target, b"old").unwrap();

        assert!(move_via_copy(&source, &target, false, false, &options()).is_err());

        assert_eq!(fs::read(&source).unwrap(), b"new");
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
