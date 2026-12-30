// Implements: CPY-SRS-014, CPY-SRS-020

use crate::cli::args::CopyOptions;
use crate::core::sparse::{copy_sparse, is_sparse};
use crate::error::{CopyError, CopyResult};
use crate::utility::helper::{create_with_mode, discard_incomplete};
use crate::utility::stream::{Source, open_source};
use indicatif::ProgressBar;
use nix::fcntl::copy_file_range;
use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;

/// Outcome of the copy_file_range fast path.
pub enum FastCopy {
    Done,
    /// copy_file_range is not usable here; the caller copies through
    /// userspace with these already-open files (reopening the destination
    /// could fail, e.g. it was just created read-only from a 0444 source).
    Fallback(Source, std::fs::File),
}

#[allow(clippy::too_many_arguments)]
pub fn fast_copy(
    source: &Path,
    destination: &Path,
    file_size: u64,
    file_mode: u32,
    maybe_sparse: bool,
    overall_pb: Option<&ProgressBar>,
    file_pb: Option<&ProgressBar>,
    options: &CopyOptions,
) -> CopyResult<FastCopy> {
    let source_data = open_source(source, file_size, &options.abort)?;
    if options.remove_destination {
        let exists = std::fs::exists(destination).unwrap_or(false);

        if exists {
            std::fs::remove_file(destination).map_err(|e| CopyError::CopyFailed {
                source: source.to_path_buf(),
                destination: destination.to_path_buf(),
                kind: e.kind(),
                reason: format!("failed to remove destination: {}", e),
            })?;
        }
    }
    let dest_file = match create_with_mode(destination, file_mode) {
        Ok(file) => file,
        Err(_e) if options.force => {
            std::fs::remove_file(destination).map_err(|e| CopyError::CopyFailed {
                source: source.to_path_buf(),
                destination: destination.to_path_buf(),
                kind: e.kind(),
                reason: format!("failed to remove destination: {}", e),
            })?;
            create_with_mode(destination, file_mode).map_err(|e| CopyError::CopyFailed {
                source: source.to_path_buf(),
                destination: destination.to_path_buf(),
                kind: e.kind(),
                reason: format!("failed to create destination: {}", e),
            })?
        }
        Err(e) => return Err(CopyError::from(e)),
    };
    let src_file = match source_data {
        Source::File(file) => file,
        Source::Stream(_) => return Ok(FastCopy::Fallback(source_data, dest_file)),
    };
    const TARGET_UPDATES: u64 = 128;
    const MIN_CHUNK: usize = 4 * 1024 * 1024;
    let chunk_size = std::cmp::max(MIN_CHUNK, (file_size / TARGET_UPDATES) as usize);

    if maybe_sparse
        && file_size > 0
        && dest_file.metadata().map(|m| m.is_file()).unwrap_or(false)
        && is_sparse(&src_file, file_size)
    {
        let copy_range = |from: &_, to: &_, position: i64, want| {
            let (mut pos_in, mut pos_out) = (position, position);
            Ok(copy_file_range(
                from,
                Some(&mut pos_in),
                to,
                Some(&mut pos_out),
                want,
            )?)
        };
        return match copy_sparse(
            &src_file,
            &dest_file,
            file_size,
            chunk_size,
            [overall_pb, file_pb],
            options,
            copy_range,
        ) {
            Ok(true) => Ok(FastCopy::Done),
            Ok(false) => Ok(rewind(src_file, dest_file)?),
            Err(_) if options.abort.load(Ordering::Relaxed) => {
                drop(dest_file);
                Err(discard_incomplete(destination, &options.reporter))
            }
            Err(error) => Err(error),
        };
    }

    let mut total_copied = 0u64;
    loop {
        if options.abort.load(Ordering::Relaxed) {
            drop(dest_file); // Close file
            return Err(discard_incomplete(destination, &options.reporter));
        }

        // Don't bound the request by file_size: procfs/sysfs files report
        // st_size 0 but still have content. Stop once the known size has been
        // copied so a regular file costs one syscall, not one plus an EOF probe.
        match copy_file_range(&src_file, None, &dest_file, None, chunk_size) {
            Ok(0) => break,
            Ok(copied) => {
                total_copied += copied as u64;
                if let Some(pb) = overall_pb {
                    pb.inc(copied as u64);
                }
                if let Some(pb) = file_pb {
                    pb.inc(copied as u64);
                }
                if file_size > 0 && total_copied >= file_size {
                    break;
                }
            }
            Err(_) => {
                for bar in [overall_pb, file_pb].into_iter().flatten() {
                    bar.dec(total_copied); // the other way counts again
                }
                return Ok(rewind(src_file, dest_file)?);
            }
        }
    }
    Ok(FastCopy::Done)
}

/// Undo any partial fast-path progress so the userspace loop starts clean.
/// Best effort: a FIFO or device destination cannot be truncated or sought,
/// and nothing was written to it if copy_file_range refused it up front.
fn rewind(mut src_file: std::fs::File, mut dest_file: std::fs::File) -> io::Result<FastCopy> {
    use std::io::{Seek, SeekFrom};
    src_file.seek(SeekFrom::Start(0))?;
    let _ = dest_file.set_len(0);
    let _ = dest_file.seek(SeekFrom::Start(0));
    Ok(FastCopy::Fallback(Source::File(src_file), dest_file))
}
