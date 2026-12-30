// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

// Implements: CPY-SRS-020

//! Copying a file with holes, so that the holes stay holes.

use crate::cli::args::CopyOptions;
use crate::error::{CopyError, CopyResult};
use indicatif::ProgressBar;
use std::fs::File;
use std::io;
use std::sync::atomic::Ordering;

fn lseek(file: &File, offset: i64, whence: i32) -> io::Result<i64> {
    use std::os::fd::AsRawFd;
    // lseek64: off_t is 32 bits on some 32-bit glibc targets (armv7).
    // SAFETY: the call takes numbers only, and `file` keeps the descriptor open.
    #[cfg(target_os = "linux")]
    let r = unsafe { libc::lseek64(file.as_raw_fd(), offset as libc::off64_t, whence) };
    // SAFETY: as above.
    #[cfg(not(target_os = "linux"))]
    let r = unsafe { libc::lseek(file.as_raw_fd(), offset as libc::off_t, whence) };
    if r >= 0 {
        Ok(r as i64)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// A file is sparse when its first hole starts before its end. The probe
/// moves the file offset, so it is reset for the offset-based copy loop.
pub fn is_sparse(src_file: &File, file_size: u64) -> bool {
    let sparse =
        matches!(lseek(src_file, 0, libc::SEEK_HOLE), Ok(hole) if (hole as u64) < file_size);
    // A failed rewind only matters to the copy loop, which uses its own offsets
    // or rewinds again before the buffered fallback.
    let _ = lseek(src_file, 0, libc::SEEK_SET);
    sparse
}

/// Copy at most `want` bytes at `position` in both files, through userspace.
/// Returns how many were copied; 0 is the end of the source.
#[cfg(any(test, not(target_os = "linux")))]
pub fn copy_through_buffer(
    source: &File,
    destination: &File,
    position: i64,
    want: usize,
) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    const BUFFER: usize = 1024 * 1024;

    let mut buffer = vec![0; want.min(BUFFER)];
    let count = source.read_at(&mut buffer, position as u64)?;
    destination.write_all_at(&buffer[..count], position as u64)?;
    Ok(count)
}

/// Copy only the data extents (SEEK_DATA/SEEK_HOLE) so holes stay holes,
/// like GNU cp's --sparse=auto, then size the destination with ftruncate.
///
/// `copy_range` copies at most so many bytes at a position in both files.
/// `false` means that the whole file has to be copied in another way, for
/// example because its size is no longer `file_size`.
///
/// # Errors
///
/// Fails if the user asked to stop, which leaves an incomplete destination, or
/// if the destination cannot get its size.
pub fn copy_sparse(
    src_file: &File,
    dest_file: &File,
    file_size: u64,
    chunk_size: usize,
    bars: [Option<&ProgressBar>; 2],
    options: &CopyOptions,
    copy_range: impl Fn(&File, &File, i64, usize) -> io::Result<usize>,
) -> CopyResult<bool> {
    let mut counted = 0;
    let mut advance = |bytes: u64| {
        counted += bytes;
        bars.iter().flatten().for_each(|bar| bar.inc(bytes));
    };
    let copied = copy_extents(
        src_file,
        dest_file,
        file_size,
        chunk_size,
        &mut advance,
        options,
        copy_range,
    )?;
    if copied && src_file.metadata()?.len() == file_size {
        dest_file.set_len(file_size)?;
        return Ok(true);
    }
    // The caller starts again. Other files share the bar, so only take back
    // what this one has added.
    bars.iter().flatten().for_each(|bar| bar.dec(counted));
    Ok(false)
}

/// The loop of [`copy_sparse`]. `false` if an extent could not be copied.
fn copy_extents(
    src_file: &File,
    dest_file: &File,
    file_size: u64,
    chunk_size: usize,
    advance: &mut impl FnMut(u64),
    options: &CopyOptions,
    copy_range: impl Fn(&File, &File, i64, usize) -> io::Result<usize>,
) -> CopyResult<bool> {
    let size = file_size as i64;
    let mut offset: i64 = 0;
    while offset < size {
        if options.abort.load(Ordering::Relaxed) {
            return Err(CopyError::interrupted());
        }
        let data_start = match lseek(src_file, offset, libc::SEEK_DATA) {
            Ok(start) => start.min(size),
            // ENXIO: only holes remain.
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) => size,
            // Any other failure says nothing about the data: copy it all.
            Err(_) => return Ok(false),
        };
        advance((data_start - offset) as u64);
        if data_start == size {
            break;
        }
        let data_end =
            lseek(src_file, data_start, libc::SEEK_HOLE).map_or(size, |end| end.min(size));
        let mut position = data_start;
        while position < data_end {
            if options.abort.load(Ordering::Relaxed) {
                return Err(CopyError::interrupted());
            }
            let want = std::cmp::min(chunk_size as i64, data_end - position) as usize;
            match copy_range(src_file, dest_file, position, want) {
                // The source ran out inside a data extent (it changed under
                // us): recopy the whole file rather than leave a hole.
                Ok(0) | Err(_) => return Ok(false),
                Ok(copied) => {
                    position += copied as i64;
                    advance(copied as u64);
                }
            }
        }
        offset = data_end;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{FileExt, MetadataExt};
    use tempfile::TempDir;

    /// APFS may store a much smaller file without holes.
    const SIZE: u64 = 64 << 20;

    /// `a`, with a hole before and after its data, and an empty `b`.
    fn fixture() -> (TempDir, File, File) {
        let dir = TempDir::new().expect("temp dir");
        let source = File::create_new(dir.path().join("a")).expect("create");
        source.set_len(SIZE).expect("set_len");
        let data = vec![7; 3 << 20];
        source.write_all_at(&data, SIZE / 2).expect("write");
        source.sync_all().expect("sync");
        let source = File::open(dir.path().join("a")).expect("open");
        let copy = File::create_new(dir.path().join("b")).expect("create");
        (dir, source, copy)
    }

    /// Linux has a faster way, so only this test runs the other one there.
    #[test]
    fn the_buffer_keeps_holes_and_data() {
        // Verifies: CPY-SRS-020
        let (dir, source, copy) = fixture();
        assert!(is_sparse(&source, SIZE));
        let bar = ProgressBar::hidden();
        let (bars, options) = ([Some(&bar), None], CopyOptions::none());
        let range = copy_through_buffer;
        let done = copy_sparse(&source, &copy, SIZE, 4 << 20, bars, &options, range);
        assert!(done.expect("copy"));
        assert_eq!(bar.position(), SIZE, "holes count as progress");
        let read = |name| std::fs::read(dir.path().join(name)).expect("read");
        assert!(read("a") == read("b"));
        assert!(copy.metadata().expect("metadata").blocks() * 512 < SIZE / 2);
    }

    #[test]
    fn a_file_that_changed_its_size_is_not_cut_or_padded() {
        // Verifies: CPY-SRS-020
        let (_dir, source, copy) = fixture();
        for planned in [SIZE - (6 << 20), SIZE + (6 << 20)] {
            let bar = ProgressBar::hidden();
            bar.inc(5);
            let (bars, options) = ([Some(&bar), None], CopyOptions::none());
            let range = copy_through_buffer;
            let done = copy_sparse(&source, &copy, planned, 4 << 20, bars, &options, range);
            assert!(!done.expect("copy"), "{planned}");
            assert_eq!(bar.position(), 5, "the next attempt counts again");
        }
    }

    #[test]
    fn a_request_to_stop_is_seen_in_a_hole() {
        // Verifies: CPY-SRS-041
        let (_dir, source, copy) = fixture();
        let options = CopyOptions::none();
        options.abort.store(true, Ordering::Relaxed);
        let range = copy_through_buffer;
        let done = copy_sparse(&source, &copy, SIZE, 4 << 20, [None, None], &options, range);
        assert!(done.is_err());
    }
}
