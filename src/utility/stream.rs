// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

// Implements: CPY-SRS-014, CPY-SRS-041

//! Reading from pipes and devices, whose data may never come.

use crate::error::{CopyError, CopyResult};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::time::Duration;

/// How often a wait for data checks for Ctrl-C.
const ABORT_CHECK: Duration = Duration::from_millis(100);
const CHUNK: usize = 64 * 1024;
/// How many chunks may wait to be written, so that both threads stay busy.
const WAITING: usize = 4;

/// A file to copy from.
#[derive(Debug)]
pub enum Source {
    /// A regular file.
    File(File),
    /// A pipe or a device, which has no size and no positions.
    Stream(Stream),
}

/// The data of a pipe or a device.
///
/// Another thread opens and reads it, because both may wait forever, deaf to
/// signals. `poll` cannot replace it: macOS does not always tell that the last
/// writer is gone. When the user stops the program, the thread ends with it.
#[derive(Debug)]
pub struct Stream {
    chunks: Receiver<io::Result<Chunk>>,
    /// Buffers to use again, which is much faster than new ones.
    used: Sender<Vec<u8>>,
    first: Option<Chunk>,
}

/// A buffer and how much of it is data; none at the end.
type Chunk = (Vec<u8>, usize);

impl Stream {
    /// Open `path` and wait for the first data, or for the end.
    fn open(path: &Path, abort: &AtomicBool) -> CopyResult<Self> {
        let (sender, chunks) = sync_channel(WAITING);
        let (used, empty) = channel();
        let path = path.to_path_buf();
        std::thread::Builder::new().spawn(move || send_all(&path, &sender, &empty))?;
        let mut stream = Self {
            chunks,
            used,
            first: None,
        };
        stream.first = Some(stream.wait(abort)?);
        Ok(stream)
    }

    /// Put the next data in `buffer`, and return how much it is; 0 at the end.
    ///
    /// # Errors
    ///
    /// Fails if the data cannot be read, or if the user asked to stop.
    pub fn read(&mut self, buffer: &mut Vec<u8>, abort: &AtomicBool) -> CopyResult<usize> {
        let (chunk, count) = match self.first.take() {
            Some(first) => first,
            None => self.wait(abort)?,
        };
        // Nobody needs the old buffer once the thread has reached the end.
        let _ = self.used.send(std::mem::replace(buffer, chunk));
        Ok(count)
    }

    fn wait(&self, abort: &AtomicBool) -> CopyResult<Chunk> {
        while !abort.load(Ordering::Relaxed) {
            match self.chunks.recv_timeout(ABORT_CHECK) {
                Ok(chunk) => return Ok(chunk?),
                Err(RecvTimeoutError::Timeout) => {}
                // The thread always sends the end or an error before it stops.
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::from(io::ErrorKind::BrokenPipe).into());
                }
            }
        }
        Err(CopyError::interrupted())
    }
}

/// Send what `path` holds, then an empty chunk, or the error that came first.
fn send_all(path: &Path, sender: &SyncSender<io::Result<Chunk>>, empty: &Receiver<Vec<u8>>) {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) => {
            // Nobody listens any more if the copy has been stopped.
            let _ = sender.send(Err(error));
            return;
        }
    };
    loop {
        let mut buffer = empty.try_recv().unwrap_or_default();
        buffer.resize(CHUNK, 0);
        let count = loop {
            match file.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                count => break count,
            }
        };
        let last = !matches!(count, Ok(1..));
        if sender.send(count.map(|count| (buffer, count))).is_err() || last {
            return;
        }
    }
}

/// Open a file to copy from. A pipe or a device is ready once it has data, so
/// that the destination is left alone until then.
///
/// `size` is what the plan knows; only a file without a size can be a stream.
///
/// # Errors
///
/// Fails if the file cannot be opened, or if the user asked to stop.
pub fn open_source(path: &Path, size: u64, abort: &AtomicBool) -> CopyResult<Source> {
    if size == 0 && !std::fs::metadata(path)?.is_file() {
        return Ok(Source::Stream(Stream::open(path, abort)?));
    }
    Ok(Source::File(File::open(path)?))
}
