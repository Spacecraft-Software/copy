// Implements: CPY-SRS-001, CPY-SRS-005, CPY-SRS-015, CPY-SRS-018, CPY-SRS-033
// Implements: CPY-SRS-035, CPY-SRS-039, CPY-SRS-041, CPY-SRS-076

use crate::cli::args::{BackupMode, CopyOptions, FollowSymlink};
#[cfg(target_os = "linux")]
use crate::core::fast_copy::{FastCopy, fast_copy};

use crate::error::{CopyError, CopyResult};
use crate::report::{Action, Record, Reporter, Severity, printable};
use crate::utility::access::Access;
use crate::utility::backup::{create_backup, generate_backup_path};
use crate::utility::helper::{
    BACKUP_IS_SOURCE, SAME_FILE, clear_destination, create_directories, create_fifo,
    create_hardlink, create_staging, create_symlink, discard_incomplete, process_umask,
    remove_staging, same_dir_entry, same_file, truncate_filename,
};
use crate::utility::overwrite::{Action as Effect, Settled, announce, occupied, settle};
use crate::utility::preprocess::{
    CopyPlan, preprocess_directory, preprocess_file, preprocess_multiple,
};
use crate::utility::preserve::{self, PreserveAttr};
use crate::utility::progress_bar::{ProgressBarStyle, SpokenProgress};
use crate::utility::stream::Source;
#[cfg(not(target_os = "linux"))]
use crate::utility::stream::open_source;
use crate::utility::verify::Verifier;
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::{path::Path, path::PathBuf};

pub fn copy(source: &Path, destination: &Path, options: &CopyOptions) -> CopyResult<()> {
    let source_metadata = match options.follow_symlink {
        FollowSymlink::Dereference | FollowSymlink::CommandLineSymlink => std::fs::metadata(source),
        FollowSymlink::NoDereference => std::fs::symlink_metadata(source),
    }
    .map_err(|e| CopyError::source(source, e))?;
    let source_root = source.parent().unwrap_or(source);
    let destination_metadata = std::fs::metadata(destination).ok();

    let plan = if source_metadata.is_dir() {
        if !options.recursive {
            return Err(CopyError::NeedsRecursive(source.to_path_buf()));
        }
        if destination_metadata.is_some_and(|found| found.is_file()) {
            return Err(CopyError::refused(
                source,
                destination,
                io::ErrorKind::NotADirectory,
                "cannot replace a file with a directory",
            ));
        }
        preprocess_directory(source, source_root, destination, options)
    } else {
        preprocess_file(
            source,
            source_root,
            destination,
            options,
            source_metadata,
            destination_metadata,
        )
    }
    .map_err(|e| e.at(source, destination))?;

    execute_copy(plan, options)
}

pub fn multiple_copy(
    sources: Vec<PathBuf>,
    destination: PathBuf,
    options: &CopyOptions,
) -> CopyResult<()> {
    let plan = preprocess_multiple(&sources, &destination, options)?;
    execute_copy(plan, options)
}

/// Files at least this large get their own progress bar under the overall one.
const PER_FILE_BAR_MIN: u64 = 64 * 1024 * 1024;

/// Report a finished step that is not a file copy.
fn report(options: &CopyOptions, action: Action, from: &Path, to: &Path, overwrites: bool) {
    options.reporter.record(
        &Record {
            action,
            source: Some(from),
            destination: to,
            bytes: None,
            overwrites,
        },
        None,
    );
}

fn execute_copy(mut plan: CopyPlan, options: &CopyOptions) -> CopyResult<()> {
    if plan.skipped_files > 0 {
        let message = match plan.skipped_files {
            1 => "skipping 1 file that is already copied".to_string(),
            count => format!("skipping {count} files that are already copied"),
        };
        options
            .reporter
            .message(Severity::Ok, "ALREADY_COPIED", &message, None);
        options.reporter.skipped(plan.skipped_files);
    }
    let mut left_out = std::mem::take(&mut plan.unlisted);
    left_out.extend(plan.special_files.iter().map(|path| {
        CopyError::path(
            path,
            io::Error::new(
                io::ErrorKind::Unsupported,
                "sockets and device nodes are not copied",
            ),
        )
    }));
    let result = if options.reporter.is_dry_run() {
        preview(plan, options)
    } else {
        let result = run_plan(plan, options);
        if let Some(message) = options.verify.as_ref().and_then(Verifier::summary) {
            let reporter = &options.reporter;
            reporter.message(Severity::Ok, "VERIFIED", &message, None);
        }
        result
    };
    // Copying the rest is useful, but exit status 0 would claim a full copy.
    match result {
        Ok(()) => CopyError::all(left_out, usize::MAX),
        Err(CopyError::Several(mut errors)) => {
            errors.append(&mut left_out);
            Err(CopyError::Several(errors))
        }
        // Nothing was copied, or not all was tried.
        Err(error @ CopyError::NeedsConsent(_)) => Err(error),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Err(error),
        Err(error) if left_out.is_empty() => Err(error),
        Err(error) => {
            left_out.insert(0, error);
            Err(CopyError::Several(left_out))
        }
    }
}

/// `--dry-run`: report every step of `plan` without carrying it out.
fn preview(mut plan: CopyPlan, options: &CopyOptions) -> CopyResult<()> {
    let reporter = &options.reporter;
    let mut occupied: HashSet<PathBuf> = occupied(&plan, options).into_iter().collect();
    if options.no_clobber {
        plan.kept_files += occupied.len();
        plan.drop_destinations(&occupied);
        occupied.clear();
    }
    reporter.skipped(plan.kept_files);
    announce(occupied.len(), options.overwrite, reporter);
    if options.preserve.links {
        plan.link_duplicate_inodes();
    }

    if !options.attributes_only {
        let mut directories: Vec<_> = plan.directories.iter().collect();
        directories.sort_by_key(|task| task.destination.components().count());
        directories.dedup_by_key(|task| &task.destination);
        for task in directories {
            if task.destination.symlink_metadata().is_err() {
                reporter.record(
                    &Record {
                        action: Action::CreateDirectory,
                        source: task.source.as_deref(),
                        destination: &task.destination,
                        bytes: None,
                        overwrites: false,
                    },
                    None,
                );
            }
        }
    }
    let show = |action, from: &Path, to: &Path| {
        report(options, action, from, to, occupied.contains(to));
    };
    for task in &plan.symlinks {
        show(Action::Symlink, &task.source, &task.destination);
    }
    if !options.attributes_only {
        for task in &plan.fifos {
            show(Action::CreateFifo, &task.source, &task.destination);
        }
    }
    for task in &plan.hardlinks {
        show(Action::HardLink, &task.source, &task.destination);
    }
    for task in &plan.files {
        if options.attributes_only {
            show(Action::CopyAttributes, &task.source, &task.destination);
            continue;
        }
        refuse_same_file(&task.source, &task.destination, options)?;
        if let Some(verifier) = &options.verify {
            verifier.refuse_streams(&task.source, &task.destination)?;
        }
        reporter.record(
            &Record {
                action: Action::Copy,
                source: Some(&task.source),
                destination: &task.destination,
                bytes: Some(task.size),
                overwrites: occupied.contains(&task.destination),
            },
            None,
        );
    }
    for task in &plan.preserved_links {
        show(Action::HardLink, &task.source, &task.destination);
    }
    Ok(())
}

/// Refuse what `copy_core` would refuse, for a dry run: a file copied onto
/// itself, unless an option removes or backs up the destination first.
fn refuse_same_file(source: &Path, destination: &Path, options: &CopyOptions) -> CopyResult<()> {
    let is_removed = options.remove_destination && !same_dir_entry(source, destination);
    let is_backed_up = options.force && options.backup.is_some_and(|mode| mode != BackupMode::None);
    if is_removed || is_backed_up || !same_file(source, destination) {
        return Ok(());
    }
    Err(same_file_error(source, destination))
}

fn same_file_error(source: &Path, destination: &Path) -> CopyError {
    CopyError::refused(source, destination, io::ErrorKind::AlreadyExists, SAME_FILE)
}

fn run_plan(mut plan: CopyPlan, options: &CopyOptions) -> CopyResult<()> {
    let reporter = &options.reporter;
    // Every question comes before the first write.
    let settled = settle(&mut plan, options)?;
    reporter.skipped(plan.kept_files);

    // Read the umask now, while single-threaded (see process_umask).
    process_umask();

    if options.preserve.links {
        plan.link_duplicate_inodes();
    }

    if !options.attributes_only {
        create_directories(&plan.directories, reporter)?;
    } else {
        for dir_task in &plan.directories {
            if let Some(src) = &dir_task.source
                && std::fs::symlink_metadata(&dir_task.destination).is_ok()
            {
                preserve::apply_preserve_attrs(src, &dir_task.destination, options.preserve)
                    .map_err(|e| CopyError::from(e).at(src, &dir_task.destination))?;
            }
        }
    }

    if !plan.symlinks.is_empty() {
        for symlink_task in &plan.symlinks {
            let overwrites = settled.guard(
                &symlink_task.source,
                &symlink_task.destination,
                Effect::Symlink,
                options,
            )?;
            create_symlink(symlink_task, options)
                .map_err(|e| e.at(&symlink_task.source, &symlink_task.destination))?;
            report(
                options,
                Action::Symlink,
                &symlink_task.source,
                &symlink_task.destination,
                overwrites,
            );
        }
        if plan.total_symlinks > 0 {
            links_created(reporter, plan.total_symlinks, "symbolic");
        }
    }
    if options.symbolic_link.is_some() {
        return settled.finish();
    }

    if !options.attributes_only {
        for fifo_task in &plan.fifos {
            let overwrites = settled.guard(
                &fifo_task.source,
                &fifo_task.destination,
                Effect::Fifo,
                options,
            )?;
            create_fifo(fifo_task, options)
                .map_err(|e| e.at(&fifo_task.source, &fifo_task.destination))?;
            report(
                options,
                Action::CreateFifo,
                &fifo_task.source,
                &fifo_task.destination,
                overwrites,
            );
        }
    }

    if options.hard_link {
        for hardlink_task in &plan.hardlinks {
            let overwrites = settled.guard(
                &hardlink_task.source,
                &hardlink_task.destination,
                Effect::HardLink,
                options,
            )?;
            create_hardlink(hardlink_task, options)
                .map_err(|e| e.at(&hardlink_task.source, &hardlink_task.destination))?;
            report(
                options,
                Action::HardLink,
                &hardlink_task.source,
                &hardlink_task.destination,
                overwrites,
            );
        }

        if plan.total_hardlinks > 0 {
            links_created(reporter, plan.total_hardlinks, "hard");
        }
        return settled.finish();
    }

    let (multi, overall_pb) = if plan.total_files >= 1 && !options.attributes_only {
        let multi = if reporter.draws_progress() && !reporter.is_accessible() {
            MultiProgress::new()
        } else {
            MultiProgress::with_draw_target(ProgressDrawTarget::hidden())
        };
        let pb = multi.add(ProgressBar::new(plan.total_size));
        options.progress_bar.apply(&pb, plan.total_files, reporter);
        (Some(multi), Some(Arc::new(pb)))
    } else {
        (None, None)
    };

    let spoken = overall_pb
        .as_deref()
        .filter(|_| reporter.draws_progress() && reporter.is_accessible())
        .map(|pb| {
            let reporter = reporter.clone();
            SpokenProgress::start(pb.clone(), SpokenProgress::INTERVAL, move |percent| {
                reporter.progress_line(&format!("Copying: {percent}%"));
            })
        });

    let completed_files = Arc::new(AtomicUsize::new(0));

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.parallel)
        .build()
        .map_err(|e| {
            CopyError::Io(io::Error::other(format!(
                "failed to create the thread pool: {e}"
            )))
        })?;

    // Files are sorted largest-first; every worker pulls the next one from a
    // shared counter (longest-processing-time-first scheduling). A plain
    // par_iter would hand one worker a contiguous chunk of the largest files
    // to copy sequentially while the others sit idle on the tail of small ones.
    let next = AtomicUsize::new(0);
    let split = Mutex::new(Vec::new());
    let per_thread_errors: Vec<Vec<(usize, CopyError)>> = pool.broadcast(|_| {
        let mut errors = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(task) = plan.files.get(i) else {
                break;
            };
            let result = copy_core(
                &task.source,
                &task.destination,
                task.size,
                task.mode,
                task.sparse,
                multi.as_ref(),
                overall_pb.as_deref(),
                &completed_files,
                plan.total_files,
                &split,
                &settled,
                options,
            );
            match result {
                Ok(overwrites) => reporter.record(
                    &Record {
                        action: if options.attributes_only {
                            Action::CopyAttributes
                        } else {
                            Action::Copy
                        },
                        source: Some(&task.source),
                        destination: &task.destination,
                        bytes: (!options.attributes_only).then_some(task.size),
                        overwrites,
                    },
                    multi.as_ref(),
                ),
                Err(e) => errors.push((i, e.at(&task.source, &task.destination))),
            }
        }
        errors
    });

    let is_spoken = spoken.is_some();
    drop(spoken);

    let mut failed = HashSet::new();
    let (interruptions, mut errors): (Vec<_>, Vec<_>) = per_thread_errors
        .into_iter()
        .flatten()
        .map(|(i, error)| {
            failed.extend(plan.files.get(i).map(|task| task.destination.as_path()));
            error
        })
        .partition(|e| e.kind() == io::ErrorKind::Interrupted);

    let linked = create_preserved_links(&plan, &failed, &split, &settled, options);
    report_split(split, reporter);
    errors.extend(linked?);
    preserve_directory_attrs(&plan, options)?;

    if !interruptions.is_empty() {
        let completed = completed_files.load(Ordering::Relaxed);
        reporter.message(
            Severity::Warn,
            "INCOMPLETE",
            &format!(
                "{completed} files were copied, {} were not",
                plan.total_files - completed
            ),
            None,
        );
        return Err(CopyError::interrupted());
    }

    if !errors.is_empty() {
        if let Some(pb) = overall_pb {
            pb.abandon_with_message("Completed with errors");
        }
        return CopyError::all(errors, plan.total_files);
    }

    if let Some(pb) = overall_pb {
        if matches!(options.progress_bar.style, ProgressBarStyle::Detailed)
            && !options.attributes_only
        {
            pb.finish_with_message(format!("Copied {} files successfully", plan.total_files));
        } else {
            pb.finish_with_message("Done".to_string());
        }
        if is_spoken {
            reporter.progress_line("Copying: done");
        }
    }

    settled.finish()
}

/// Warn about files whose other names keep the old content.
fn report_split(split: Mutex<Vec<Split>>, reporter: &Reporter) {
    // Implements: CPY-SRS-080
    let split = split.into_inner().unwrap_or_else(PoisonError::into_inner);
    // Each replaced name takes one link away, so the first one saw them all.
    let mut files: HashMap<_, (u64, u64)> = HashMap::new();
    for old in &split {
        let (links, replaced) = files.entry((old.device, old.inode)).or_default();
        *links = old.links.max(*links);
        *replaced += 1;
    }
    for old in &split {
        let is_split = files
            .get(&(old.device, old.inode))
            .is_some_and(|(links, replaced)| links > replaced);
        if is_split && let Some(name) = &old.name {
            reporter.message(
                Severity::Warn,
                "HARD_LINKS",
                &format!(
                    "`{}` had other hard links, which keep the old content",
                    printable(name)
                ),
                None,
            );
        }
    }
}

fn links_created(reporter: &Reporter, count: usize, kind: &str) {
    let links = if count == 1 { "link" } else { "links" };
    let message = format!("created {count} {kind} {links}");
    reporter.message(Severity::Ok, "LINKS_CREATED", &message, None);
}

/// Copy one file. Tells whether an existing file was replaced.
#[allow(clippy::too_many_arguments)]
fn copy_core(
    source: &Path,
    destination: &Path,
    file_size: u64,
    file_mode: u32,
    maybe_sparse: bool,
    multi: Option<&MultiProgress>,
    overall_pb: Option<&ProgressBar>,
    completed_files: &AtomicUsize,
    total_files: usize,
    split: &Mutex<Vec<Split>>,
    settled: &Settled,
    options: &CopyOptions,
) -> CopyResult<bool> {
    if options.attributes_only {
        if std::fs::metadata(destination).is_ok_and(|found| found.is_dir()) {
            // Without this, the directory would get the mode of the file.
            return Err(CopyError::refused(
                source,
                destination,
                io::ErrorKind::IsADirectory,
                "cannot overwrite a directory with a file",
            ));
        }
        let overwrites = settled.guard(source, destination, Effect::Write, options)?;
        if std::fs::symlink_metadata(destination).is_err() {
            // GNU cp creates an empty destination to carry the attributes.
            std::fs::File::create(destination)?;
        }
        preserve::apply_preserve_attrs(source, destination, options.preserve)?;
        return Ok(overwrites);
    }

    // Refuse to copy a file onto itself (also via a symlink or hard link to
    // it): the destination would be truncated before it is read. GNU cp
    // allows it only with --force --backup, where the backup becomes the source.
    // One lstat of the destination answers the common case (absent) and
    // feeds the consent, same-file and dangling-symlink checks below.
    let dest_lmeta = std::fs::symlink_metadata(destination).ok();
    let overwrites =
        dest_lmeta.is_some() && settled.guard(source, destination, Effect::Write, options)?;
    let mut is_same_file = dest_lmeta.is_some() && same_file(source, destination);
    let progress = Progress {
        multi,
        overall_pb,
        completed_files,
        total_files,
        split,
    };
    let file = SourceFile {
        size: file_size,
        mode: file_mode,
        maybe_sparse,
    };
    if let Some(verifier) = &options.verify {
        verifier.refuse_streams(source, destination)?;
        let replaced = Replaced {
            entry: dest_lmeta,
            is_same_file,
        };
        copy_verified(
            source,
            destination,
            &file,
            replaced,
            &progress,
            settled,
            options,
        )?;
        return Ok(overwrites);
    }
    if is_same_file && options.remove_destination && !same_dir_entry(source, destination) {
        // A symlink or hard link to the source can be removed without
        // touching the source; the source's own directory entry cannot.
        std::fs::remove_file(destination)?;
        is_same_file = false;
    }
    let backup_of_self;
    let mut is_moved_away = false;
    let copy_from_backup =
        is_same_file && options.force && options.backup.is_some_and(|b| b != BackupMode::None);
    let source = if copy_from_backup {
        backup_of_self = generate_backup_path(destination, options.backup.unwrap())?;
        create_backup(destination, &backup_of_self)?;
        is_moved_away = true;
        backup_of_self.as_path()
    } else {
        source
    };
    if is_same_file && !copy_from_backup {
        return Err(same_file_error(source, destination));
    }

    if let Some(backup_mode) = options.backup
        && backup_mode != BackupMode::None
        && destination.try_exists().unwrap_or(false)
        && !is_same_file
    {
        let backup_path = generate_backup_path(destination, backup_mode)?;
        if same_file(source, &backup_path) {
            return Err(CopyError::refused(
                source,
                destination,
                io::ErrorKind::AlreadyExists,
                BACKUP_IS_SOURCE,
            ));
        }
        create_backup(destination, &backup_path)?;
        is_moved_away = true;
    }

    if options.remove_destination {
        // A missing destination is the normal case; any other failure means the
        // destination the user asked to replace is still there.
        match std::fs::remove_file(destination) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(CopyError::CopyFailed {
                    source: source.to_path_buf(),
                    destination: destination.to_path_buf(),
                    kind: e.kind(),
                    reason: format!("failed to remove destination: {}", e),
                });
            }
        }
    } else if !is_moved_away
        && dest_lmeta.as_ref().is_some_and(|m| m.is_symlink())
        && let Err(e) = std::fs::metadata(destination)
    {
        if options.force && e.raw_os_error() == Some(libc::ELOOP) {
            // -f: a destination that cannot be opened is removed and retried.
            std::fs::remove_file(destination)?;
        } else {
            return Err(dangling_symlink_error(source, destination));
        }
    }

    write_file(source, destination, &file, None, &progress, options)?;
    Ok(overwrites)
}

/// What the plan knows about a file.
struct SourceFile {
    size: u64,
    mode: u32,
    maybe_sparse: bool,
}

/// Where the progress of a copy is shown and counted.
struct Progress<'a> {
    multi: Option<&'a MultiProgress>,
    overall_pb: Option<&'a ProgressBar>,
    completed_files: &'a AtomicUsize,
    total_files: usize,
    /// `--verify`: the existing files that were replaced.
    split: &'a Mutex<Vec<Split>>,
}

/// A name that no longer stands for the old file.
struct Split {
    /// None if `--preserve=links` replaced it, as it does without a check.
    name: Option<PathBuf>,
    device: u64,
    inode: u64,
    links: u64,
}

impl Split {
    fn new(name: Option<&Path>, old: &std::fs::Metadata) -> Self {
        Self {
            name: name.map(Path::to_path_buf),
            device: old.dev(),
            inode: old.ino(),
            links: old.nlink(),
        }
    }
}

/// What was at the destination before the copy.
struct Replaced {
    entry: Option<std::fs::Metadata>,
    is_same_file: bool,
}

/// `--verify`: write and check the copy in a directory beside the destination,
/// and rename it into place when it is right. Until then, nothing that was there
/// is touched. It is refused in the same cases as a copy without a check.
fn copy_verified(
    source: &Path,
    destination: &Path,
    file: &SourceFile,
    replaced: Replaced,
    progress: &Progress,
    settled: &Settled,
    options: &CopyOptions,
) -> CopyResult<()> {
    let backup_mode = options.backup.filter(|mode| *mode != BackupMode::None);
    let can_be_same = options.remove_destination && !same_dir_entry(source, destination)
        || options.force && backup_mode.is_some();
    if replaced.is_same_file && !can_be_same {
        return Err(same_file_error(source, destination));
    }
    let backup_path = match backup_mode {
        Some(mode) if destination.try_exists().unwrap_or(false) => {
            Some(generate_backup_path(destination, mode)?)
        }
        _ => None,
    };
    if let Some(backup_path) = &backup_path
        && !replaced.is_same_file
        && same_file(source, backup_path)
    {
        return Err(CopyError::refused(
            source,
            destination,
            io::ErrorKind::AlreadyExists,
            BACKUP_IS_SOURCE,
        ));
    }

    // Without an option that removes the entry, the file is written to as it is:
    // through a symbolic link, and only with the permission to write.
    let mut target = destination.to_path_buf();
    let mut written_to = None;
    let access_lost = |lost| CopyError::AccessLost {
        source: source.to_path_buf(),
        destination: destination.to_path_buf(),
        lost,
    };
    if let Some(entry) = &replaced.entry
        && backup_path.is_none()
        && !options.remove_destination
    {
        let opened = std::fs::OpenOptions::new().write(true).open(destination);
        match opened {
            Ok(opened) => {
                target = destination.canonicalize()?;
                written_to = Some(Access::of(&opened).map_err(access_lost)?);
            }
            Err(error)
                if entry.is_symlink()
                    && destination.metadata().is_err()
                    && !(options.force && error.raw_os_error() == Some(libc::ELOOP)) =>
            {
                return Err(dangling_symlink_error(source, destination));
            }
            Err(_) if options.force && !entry.is_dir() => {}
            Err(error) => return Err(CopyError::from(error)),
        }
    }

    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = create_staging(parent).map_err(|error| CopyError::path(parent, error))?;
    let staged = staging.join("file");
    let put_in_place = || {
        // Find out with an empty file, and not after a long copy.
        if let Some(old) = &written_to
            && !old.is_ordinary(&staging.metadata()?)
        {
            let probe = staging.join("probe");
            std::fs::File::create(&probe)?;
            old.give(&probe).map_err(access_lost)?;
            std::fs::remove_file(&probe)?;
        }
        let keep = |staged: &Path| match &written_to {
            Some(old) => old.give(staged).map_err(access_lost),
            None => Ok(()),
        };
        write_file(
            source,
            &staged,
            file,
            written_to.is_some().then_some(&keep),
            progress,
            options,
        )?;
        if options.abort.load(Ordering::Relaxed) {
            return Err(CopyError::interrupted());
        }
        // The copy may have taken long enough for a file to appear.
        if destination.symlink_metadata().is_ok() {
            settled.guard(source, destination, Effect::Write, options)?;
        }
        if let Some(backup_path) = &backup_path {
            create_backup(destination, backup_path)?;
        }
        std::fs::rename(&staged, &target)?;
        if let Some(old) = &written_to
            && let Ok(mut split) = progress.split.lock()
        {
            split.push(Split::new(Some(destination), old.metadata()));
        }
        Ok(())
    };
    let result = put_in_place();
    remove_staging(&staging, &options.reporter);
    result.map_err(|error| error.renamed(&staged, destination))
}

/// GNU cp refuses to create the target of a dangling destination symlink.
fn dangling_symlink_error(source: &Path, destination: &Path) -> CopyError {
    CopyError::refused(
        source,
        destination,
        io::ErrorKind::AlreadyExists,
        "not writing through dangling symlink",
    )
}

/// Gives the new file what the old one had.
type Keep<'a> = &'a dyn Fn(&Path) -> CopyResult<()>;

/// Copy the content and the attributes, and check them if asked. `keep` comes
/// after the check and before the attributes of the source.
fn write_file(
    source: &Path,
    destination: &Path,
    file: &SourceFile,
    keep: Option<Keep>,
    progress: &Progress,
    options: &CopyOptions,
) -> CopyResult<()> {
    let &SourceFile {
        size: file_size,
        mode: file_mode,
        maybe_sparse,
    } = file;
    let &Progress {
        multi,
        overall_pb,
        completed_files,
        total_files,
        ..
    } = progress;
    if let Some(reflink_mode) = options.reflink {
        use crate::cli::args::ReflinkMode;
        if reflink_mode != ReflinkMode::Never {
            if destination.try_exists().unwrap_or(false) {
                return Err(CopyError::ReflinkFailed {
                    source: source.to_path_buf(),
                    destination: destination.to_path_buf(),
                });
            }

            match reflink_copy::reflink(source, destination) {
                Ok(()) => {
                    if let Some(pb) = overall_pb {
                        pb.inc(file_size);
                    }
                    verify(source, destination, options)?;
                    if let Some(keep) = keep {
                        keep(destination)?;
                    }
                    if options.preserve != PreserveAttr::none() {
                        preserve::apply_preserve_attrs(source, destination, options.preserve)
                            .map_err(CopyError::from)?;
                    }
                    update_progress(overall_pb, completed_files, total_files, options);
                    return Ok(());
                }
                Err(_e) if reflink_mode == ReflinkMode::Always => {
                    return Err(CopyError::ReflinkFailed {
                        source: source.to_path_buf(),
                        destination: destination.to_path_buf(),
                    });
                }
                Err(_) => {}
            }
        }
    }

    let file_pb = match multi {
        Some(m) if file_size >= PER_FILE_BAR_MIN => Some(m.add(new_file_bar(source, file_size))),
        _ => None,
    };

    let create_mode = file_mode | added_mode(options);

    #[cfg(target_os = "linux")]
    let (mut source_data, dest_file) = {
        if options.abort.load(Ordering::Relaxed) {
            return Err(CopyError::interrupted());
        }
        match fast_copy(
            source,
            destination,
            file_size,
            create_mode,
            maybe_sparse,
            overall_pb,
            file_pb.as_ref(),
            options,
        )? {
            FastCopy::Done => {
                finish_file_bar(multi, file_pb);
                finish_file(source, destination, file_mode, keep, options)?;
                update_progress(overall_pb, completed_files, total_files, options);
                return Ok(());
            }
            FastCopy::Fallback(source_data, dest_file) => (source_data, dest_file),
        }
    };

    #[cfg(not(target_os = "linux"))]
    let (mut source_data, dest_file) = {
        use crate::core::sparse::{copy_sparse, copy_through_buffer, is_sparse};
        use crate::utility::helper::create_with_mode;
        use std::io::{Seek, SeekFrom};

        let mut source_data = open_source(source, file_size, &options.abort)?;
        let mut dest_file = match create_with_mode(destination, create_mode) {
            Ok(file) => file,
            Err(_e) if options.force => {
                std::fs::remove_file(destination)?;
                create_with_mode(destination, create_mode)?
            }
            Err(e) => return Err(CopyError::Io(e)),
        };
        if let Source::File(src_file) = &mut source_data
            && maybe_sparse
            && dest_file.metadata().is_ok_and(|data| data.is_file())
            && is_sparse(src_file, file_size)
        {
            const CHUNK: usize = 4 * 1024 * 1024;
            let bars = [overall_pb, file_pb.as_ref()];
            let done = copy_sparse(
                src_file,
                &dest_file,
                file_size,
                CHUNK,
                bars,
                options,
                copy_through_buffer,
            );
            if done.is_err() && options.abort.load(Ordering::Relaxed) {
                drop(dest_file);
                return Err(discard_incomplete(destination, &options.reporter));
            }
            if done? {
                finish_file_bar(multi, file_pb);
                finish_file(source, destination, file_mode, keep, options)?;
                update_progress(overall_pb, completed_files, total_files, options);
                return Ok(());
            }
            src_file.seek(SeekFrom::Start(0))?;
            dest_file.set_len(0)?;
            dest_file.seek(SeekFrom::Start(0))?;
        }
        (source_data, dest_file)
    };

    let buffer_size: usize = if file_size < 1024 * 1024 {
        64 * 1024
    } else if file_size < 8 * 1024 * 1024 {
        256 * 1024
    } else if file_size < 64 * 1024 * 1024 {
        512 * 1024
    } else if file_size < 512 * 1024 * 1024 {
        1024 * 1024
    } else {
        2 * 1024 * 1024
    };

    let mut dest_file = std::io::BufWriter::with_capacity(buffer_size, dest_file);
    let mut buffer = vec![0u8; buffer_size];

    const MAX_UPDATES: u64 = 128;
    let update_threshold = if file_size > MAX_UPDATES * buffer_size as u64 {
        file_size / MAX_UPDATES
    } else {
        buffer_size as u64
    };

    let mut accumulated_bytes = 0u64;

    loop {
        let next = if options.abort.load(Ordering::Relaxed) {
            Err(CopyError::interrupted())
        } else {
            match &mut source_data {
                Source::File(file) => file.read(&mut buffer).map_err(CopyError::from),
                Source::Stream(stream) => stream.read(&mut buffer, &options.abort),
            }
        };
        let bytes_read = match next {
            Ok(count) => count,
            Err(_) if options.abort.load(Ordering::Relaxed) => {
                dest_file.flush()?;
                drop(dest_file);
                return Err(discard_incomplete(destination, &options.reporter));
            }
            Err(error) => return Err(error),
        };
        if bytes_read == 0 {
            break;
        }
        dest_file.write_all(&buffer[..bytes_read])?;

        accumulated_bytes += bytes_read as u64;
        if accumulated_bytes >= update_threshold {
            if let Some(pb) = overall_pb {
                pb.inc(accumulated_bytes);
            }
            if let Some(pb) = &file_pb {
                pb.inc(accumulated_bytes);
            }
            accumulated_bytes = 0;
        }
    }

    if accumulated_bytes > 0 {
        if let Some(pb) = overall_pb {
            pb.inc(accumulated_bytes);
        }
        if let Some(pb) = &file_pb {
            pb.inc(accumulated_bytes);
        }
    }

    dest_file.flush()?;
    finish_file_bar(multi, file_pb);

    finish_file(source, destination, file_mode, keep, options)?;
    update_progress(overall_pb, completed_files, total_files, options);
    Ok(())
}

/// `--verify`, before the attributes: they can take the right to read away, and
/// reading changes the access time.
fn verify(source: &Path, destination: &Path, options: &CopyOptions) -> CopyResult<()> {
    match &options.verify {
        Some(verifier) => verifier.compare(source, destination, &options.abort),
        None => Ok(()),
    }
}

/// A read-only source (e.g. 0444) is created writable first so that xattrs and
/// ACLs can still be applied, and readable if it is read again: somebody else's
/// file can be readable for us but not for its owner. `finish_file` narrows it.
fn added_mode(options: &CopyOptions) -> u32 {
    if options.verify.is_some() {
        0o600
    } else {
        0o200
    }
}

/// Verify, apply preserved attributes, then drop the owner bits added at
/// creation when the source did not have them (mode & !umask, like GNU cp).
fn finish_file(
    source: &Path,
    destination: &Path,
    file_mode: u32,
    keep: Option<Keep>,
    options: &CopyOptions,
) -> CopyResult<()> {
    verify(source, destination, options)?;
    if let Some(keep) = keep {
        keep(destination)?;
    }
    if options.preserve != PreserveAttr::none() {
        preserve::apply_preserve_attrs(source, destination, options.preserve)
            .map_err(CopyError::from)?;
    }
    // An old file has its own mode, and only a read-only source changes that.
    #[cfg(unix)]
    let added = if keep.is_some() {
        0o200
    } else {
        added_mode(options)
    };
    #[cfg(unix)]
    if file_mode & added != added && !options.preserve.mode {
        use std::os::unix::fs::PermissionsExt;
        let mode = file_mode & !process_umask();
        std::fs::set_permissions(destination, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// `--preserve=links`: link the other names of each file to its copy, which has
/// to be there already. Where the copy failed, what is at these names stays, and
/// an error for each is returned.
fn create_preserved_links(
    plan: &CopyPlan,
    failed: &HashSet<&Path>,
    split: &Mutex<Vec<Split>>,
    settled: &Settled,
    options: &CopyOptions,
) -> CopyResult<Vec<CopyError>> {
    // Implements: CPY-SRS-077
    let mut errors = Vec::new();
    for task in &plan.preserved_links {
        if failed.contains(task.source.as_path()) {
            errors.push(CopyError::refused(
                &task.source,
                &task.destination,
                io::ErrorKind::Other,
                "not linked, because the file was not copied",
            ));
            continue;
        }
        let overwrites = settled.guard(&task.source, &task.destination, Effect::Relink, options)?;
        if let Ok(old) = task.destination.symlink_metadata() {
            clear_destination(&task.source, &task.destination, options)
                .map_err(|e| e.at(&task.source, &task.destination))?;
            if options.verify.is_some()
                && let Ok(mut split) = split.lock()
            {
                split.push(Split::new(None, &old));
            }
        }
        std::fs::hard_link(&task.source, &task.destination)
            .map_err(|e| CopyError::from(e).at(&task.source, &task.destination))?;
        report(
            options,
            Action::HardLink,
            &task.source,
            &task.destination,
            overwrites,
        );
    }
    Ok(errors)
}

/// Directory attributes go last and deepest-first: a read-only or
/// timestamp-preserved directory must not be touched before its contents.
fn preserve_directory_attrs(plan: &CopyPlan, options: &CopyOptions) -> CopyResult<()> {
    if options.preserve == PreserveAttr::none() || options.attributes_only {
        return Ok(());
    }
    for dir_task in plan.directories.iter().rev() {
        if let Some(src) = &dir_task.source
            && dir_task.destination.is_dir()
        {
            preserve::apply_preserve_attrs(src, &dir_task.destination, options.preserve)
                .map_err(|e| CopyError::from(e).at(src, &dir_task.destination))?;
        }
    }
    Ok(())
}

fn new_file_bar(source: &Path, file_size: u64) -> ProgressBar {
    let name = source
        .file_name()
        .map(|name| printable(Path::new(name)))
        .unwrap_or_default();
    let pb = ProgressBar::new(file_size);
    pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "  {msg:<32} {bar:20} {binary_bytes}/{binary_total_bytes} {binary_bytes_per_sec}",
            )
            .unwrap_or_else(|_| ProgressStyle::default_bar()),
    );
    pb.set_message(truncate_filename(&name, 32));
    pb
}

fn finish_file_bar(multi: Option<&MultiProgress>, file_pb: Option<ProgressBar>) {
    if let (Some(m), Some(pb)) = (multi, file_pb) {
        pb.finish_and_clear();
        m.remove(&pb);
    }
}

fn update_progress(
    overall_pb: Option<&ProgressBar>,
    completed_files: &AtomicUsize,
    total_files: usize,
    options: &CopyOptions,
) {
    let completed = completed_files.fetch_add(1, Ordering::Relaxed) + 1;
    if let Some(pb) = overall_pb
        && matches!(options.progress_bar.style, ProgressBarStyle::Detailed)
    {
        pb.set_message(format!("Copying: {}/{} files", completed, total_files));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::overwrite::Overwrite;
    use crate::utility::progress_bar::ProgressOptions;
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use tempfile::TempDir;
    fn default_copy_options() -> CopyOptions {
        CopyOptions {
            recursive: false,
            resume: false,
            reporter: Reporter::default(),
            look: crate::appearance::Preferences::default(),
            update: false,
            no_clobber: false,
            force: false,
            overwrite: Overwrite::Allow,
            preserve: PreserveAttr::none(),
            backup: None,
            symbolic_link: None,
            hard_link: false,
            follow_symlink: FollowSymlink::NoDereference,
            attributes_only: false,
            remove_destination: false,
            reflink: None,
            verify: None,
            parents: false,
            parallel: 1,
            exclude_rules: None,
            progress_bar: ProgressOptions::default(),
            abort: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn a_file_that_its_owner_may_not_read_is_checked() {
        // Verifies: CPY-SRS-073
        use crate::utility::verify::Algorithm;
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let (source, copy) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&source, "A").unwrap();
        let mut options = default_copy_options();
        options.verify = Some(Verifier::new(Algorithm::Xxh3).unwrap());
        // As for a file of somebody else that we can read as "others".
        let file = SourceFile {
            size: 1,
            mode: 0o004,
            maybe_sparse: false,
        };
        let progress = Progress {
            multi: None,
            overall_pb: None,
            completed_files: &AtomicUsize::new(0),
            total_files: 1,
            split: &Mutex::new(Vec::new()),
        };
        write_file(&source, &copy, &file, None, &progress, &options).unwrap();
        let mode = fs::metadata(&copy).unwrap().permissions().mode();
        assert_eq!(mode & 0o700, 0, "{mode:o}");
    }

    #[test]
    fn test_copy_single_file() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("source.txt");
        let dest = temp_dir.path().join("dest.txt");

        fs::write(&source, b"test content").unwrap();

        let options = default_copy_options();
        copy(&source, &dest, &options).unwrap();

        assert!(dest.exists());
        let content = fs::read_to_string(&dest).unwrap();
        assert_eq!(content, "test content");
    }

    #[test]
    fn test_copy_directory_without_recursive_fails() {
        let temp_dir = TempDir::new().unwrap();
        let source_dir = temp_dir.path().join("source_dir");
        let dest_dir = temp_dir.path().join("dest_dir");

        fs::create_dir(&source_dir).unwrap();

        let options = default_copy_options();
        let result = copy(&source_dir, &dest_dir, &options);

        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("`-r` was not given")
        );
    }

    #[test]
    fn test_copy_directory_with_recursive() {
        let temp_dir = TempDir::new().unwrap();
        let source_dir = temp_dir.path().join("source_dir");
        let dest_dir = temp_dir.path().join("dest_dir");

        fs::create_dir(&source_dir).unwrap();
        fs::write(source_dir.join("file.txt"), b"content").unwrap();
        fs::create_dir(&dest_dir).unwrap();

        let mut options = default_copy_options();
        options.recursive = true;

        copy(&source_dir, &dest_dir, &options).unwrap();

        assert!(dest_dir.exists());
        assert!(dest_dir.join("source_dir").join("file.txt").exists());
        let content = fs::read_to_string(dest_dir.join("source_dir").join("file.txt")).unwrap();
        assert_eq!(content, "content");
    }

    #[test]
    fn test_copy_with_force_overwrites() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("source.txt");
        let dest = temp_dir.path().join("dest.txt");

        fs::write(&source, b"new content").unwrap();
        fs::write(&dest, b"old content").unwrap();

        let mut options = default_copy_options();
        options.force = true;

        copy(&source, &dest, &options).unwrap();

        let content = fs::read_to_string(&dest).unwrap();
        assert_eq!(content, "new content");
    }

    #[test]
    fn test_copy_preserves_timestamps() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("source.txt");
        let dest = temp_dir.path().join("dest.txt");

        fs::write(&source, b"test").unwrap();

        let mut options = default_copy_options();
        options.preserve.timestamps = true;

        copy(&source, &dest, &options).unwrap();

        let src_mtime = fs::metadata(&source).unwrap().modified().unwrap();
        let dest_mtime = fs::metadata(&dest).unwrap().modified().unwrap();

        let diff = if src_mtime > dest_mtime {
            src_mtime.duration_since(dest_mtime).unwrap()
        } else {
            dest_mtime.duration_since(src_mtime).unwrap()
        };

        assert!(diff.as_secs() < 1);
    }

    #[test]
    fn test_multiple_copy() {
        let temp_dir = TempDir::new().unwrap();
        let source1 = temp_dir.path().join("source1.txt");
        let source2 = temp_dir.path().join("source2.txt");
        let dest_dir = temp_dir.path().join("dest");

        fs::write(&source1, b"content1").unwrap();
        fs::write(&source2, b"content2").unwrap();
        fs::create_dir(&dest_dir).unwrap();

        let sources = vec![source1.clone(), source2.clone()];
        let options = default_copy_options();

        multiple_copy(sources, dest_dir.clone(), &options).unwrap();

        assert!(dest_dir.join("source1.txt").exists());
        assert!(dest_dir.join("source2.txt").exists());
    }

    #[test]
    fn test_copy_empty_file() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("empty.txt");
        let dest = temp_dir.path().join("empty_copy.txt");

        fs::write(&source, b"").unwrap();

        let options = default_copy_options();
        copy(&source, &dest, &options).unwrap();

        assert!(dest.exists());
        let content = fs::read(&dest).unwrap();
        assert_eq!(content.len(), 0);
    }

    #[test]
    fn test_copy_large_buffer_calculation() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("large.txt");
        let dest = temp_dir.path().join("large_copy.txt");

        // Create a file larger than 64MB to test buffer size calculation
        let content = vec![b'x'; 70 * 1024 * 1024]; // 70MB
        fs::write(&source, content).unwrap();

        let options = default_copy_options();
        copy(&source, &dest, &options).unwrap();

        assert!(dest.exists());
        assert_eq!(fs::metadata(&dest).unwrap().len(), 70 * 1024 * 1024);
    }
}
