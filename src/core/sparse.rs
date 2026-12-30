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
/// `false` means that the whole file has to be copied in another way.
pub fn copy_sparse(
    src_file: &File,
    dest_file: &File,
    file_size: u64,
    chunk_size: usize,
    bars: [Option<&ProgressBar>; 2],
    options: &CopyOptions,
    copy_range: impl Fn(&File, &File, i64, usize) -> io::Result<usize>,
) -> CopyResult<bool> {
    let advance = |bytes: u64| bars.iter().flatten().for_each(|bar| bar.inc(bytes));
    let mut offset: i64 = 0;
    while (offset as u64) < file_size {
        let data_start = match lseek(src_file, offset, libc::SEEK_DATA) {
            Ok(start) => start,
            // ENXIO: only holes remain.
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) => break,
            // Any other failure says nothing about the data: copy it all.
            Err(_) => return Ok(false),
        };
        let data_end = lseek(src_file, data_start, libc::SEEK_HOLE).unwrap_or(file_size as i64);
        advance((data_start - offset) as u64);
        let mut position = data_start;
        while position < data_end {
            if options.abort.load(Ordering::Relaxed) {
                return Err(CopyError::Io(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Operation aborted by user",
                )));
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
    dest_file.set_len(file_size)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{FileExt, MetadataExt};

    /// Linux has a faster way, so only this test runs the other one there.
    #[test]
    fn the_buffer_keeps_holes_and_data() {
        // Verifies: CPY-SRS-020
        const SIZE: u64 = 16 << 20;
        let dir = tempfile::TempDir::new().expect("temp dir");
        let source = File::create_new(dir.path().join("a")).expect("create");
        source.set_len(SIZE).expect("set_len");
        let data = vec![7; 3 << 20];
        source.write_all_at(&data, SIZE / 2).expect("write");
        source.sync_all().expect("sync");
        let source = File::open(dir.path().join("a")).expect("open");
        assert!(is_sparse(&source, SIZE));

        let copy = File::create_new(dir.path().join("b")).expect("create");
        let done = copy_sparse(
            &source,
            &copy,
            SIZE,
            4 << 20,
            [None, None],
            &CopyOptions::none(),
            copy_through_buffer,
        );
        assert!(done.expect("copy"));
        let read = |name| std::fs::read(dir.path().join(name)).expect("read");
        assert!(read("a") == read("b"));
        assert!(copy.metadata().expect("metadata").blocks() * 512 < SIZE / 2);
    }
}
