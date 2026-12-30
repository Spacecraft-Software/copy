// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! `--verify`: read a copied file and its source again and compare checksums.
//!
//! XXH3 is built in. The other algorithms come from programs of the system, so
//! that `copy` carries no cryptography of its own. Each program first has to
//! give the known checksum of no data, before anything is copied.

// Implements: CPY-SRS-073, CPY-SRS-074, CPY-SRS-075

use crate::error::{CopyError, CopyResult};
use crate::utility::helper::supported;
use clap::ValueEnum;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use xxhash_rust::xxh3::Xxh3;

/// From this size on, the source and the copy are read at the same time.
const PARALLEL_MIN: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Algorithm {
    /// built in, and the fastest; finds errors, not forgery
    Xxh3,
    #[value(alias = "md-5")]
    Md5,
    #[value(alias = "sha-1")]
    Sha1,
    #[value(alias = "sha-224")]
    Sha224,
    #[value(alias = "sha-256")]
    Sha256,
    #[value(alias = "sha-384")]
    Sha384,
    #[value(alias = "sha-512")]
    Sha512,
    #[value(name = "sha3-256")]
    Sha3_256,
    #[value(name = "sha3-512")]
    Sha3_512,
    #[value(alias = "b2")]
    Blake2b,
    #[value(alias = "b3")]
    Blake3,
    Sm3,
    Xxh64,
    Xxh128,
}

impl Algorithm {
    fn name(self) -> &'static str {
        match self {
            Self::Xxh3 => "XXH3",
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha224 => "SHA-224",
            Self::Sha256 => "SHA-256",
            Self::Sha384 => "SHA-384",
            Self::Sha512 => "SHA-512",
            Self::Sha3_256 => "SHA3-256",
            Self::Sha3_512 => "SHA3-512",
            Self::Blake2b => "BLAKE2b",
            Self::Blake3 => "BLAKE3",
            Self::Sm3 => "SM3",
            Self::Xxh64 => "XXH64",
            Self::Xxh128 => "XXH128",
        }
    }

    /// The commands that can compute it, the best known first. Each one reads
    /// standard input, so no file name can be taken for an option, and prints
    /// the checksum first.
    fn commands(self) -> &'static [&'static str] {
        match self {
            Self::Xxh3 => &[],
            Self::Md5 => &[
                "md5sum",
                "cksum -a md5 --untagged",
                "md5 -q",
                "openssl dgst -r -md5",
            ],
            Self::Sha1 => &["sha1sum", "shasum -a 1", "openssl dgst -r -sha1"],
            Self::Sha224 => &["sha224sum", "shasum -a 224", "openssl dgst -r -sha224"],
            Self::Sha256 => &["sha256sum", "shasum -a 256", "openssl dgst -r -sha256"],
            Self::Sha384 => &["sha384sum", "shasum -a 384", "openssl dgst -r -sha384"],
            Self::Sha512 => &["sha512sum", "shasum -a 512", "openssl dgst -r -sha512"],
            Self::Sha3_256 => &[
                "cksum -a sha3 -l 256 --untagged",
                "openssl dgst -r -sha3-256",
            ],
            Self::Sha3_512 => &[
                "cksum -a sha3 -l 512 --untagged",
                "openssl dgst -r -sha3-512",
            ],
            Self::Blake2b => &[
                "b2sum",
                "cksum -a blake2b --untagged",
                "openssl dgst -r -blake2b512",
            ],
            Self::Blake3 => &["b3sum"],
            Self::Sm3 => &["cksum -a sm3 --untagged", "openssl dgst -r -sm3"],
            Self::Xxh64 => &["xxh64sum", "xxhsum -H1"],
            Self::Xxh128 => &["xxh128sum", "xxhsum -H2"],
        }
    }

    /// The checksum of no data.
    fn of_nothing(self) -> &'static str {
        match self {
            Self::Xxh3 => "2d06800538d394c2",
            Self::Md5 => "d41d8cd98f00b204e9800998ecf8427e",
            Self::Sha1 => "da39a3ee5e6b4b0d3255bfef95601890afd80709",
            Self::Sha224 => "d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f",
            Self::Sha256 => "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            Self::Sha384 => {
                "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da\
                 274edebfe76f65fbd51ad2f14898b95b"
            }
            Self::Sha512 => {
                "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce\
                 47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
            }
            Self::Sha3_256 => "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a",
            Self::Sha3_512 => {
                "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a6\
                 15b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26"
            }
            Self::Blake2b => {
                "786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419\
                 d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce"
            }
            Self::Blake3 => "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
            Self::Sm3 => "1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b",
            Self::Xxh64 => "ef46db3751d8e999",
            Self::Xxh128 => "99aa06d3014798d86001c324468d497f",
        }
    }

    /// The first command that is installed and computes this algorithm.
    fn find_command(self) -> Option<&'static str> {
        self.commands().iter().copied().find(|command| {
            digest_with(command, Stdio::null(), &AtomicBool::new(false))
                .is_ok_and(|digest| digest == self.of_nothing())
        })
    }
}

/// Compares files after they were copied.
#[derive(Debug, Clone)]
pub struct Verifier {
    algorithm: Algorithm,
    /// `None` for the one that is built in.
    command: Option<&'static str>,
    verified: Arc<AtomicUsize>,
}

impl Verifier {
    /// # Errors
    /// The message for the user when no installed program knows `algorithm`.
    pub fn new(algorithm: Algorithm) -> Result<Self, String> {
        let command = algorithm.find_command();
        if command.is_none() && algorithm != Algorithm::Xxh3 {
            let programs: Vec<_> = algorithm
                .commands()
                .iter()
                .filter_map(|command| command.split(' ').next())
                .map(|program| format!("`{program}`"))
                .collect();
            let usable: Vec<_> = Algorithm::value_variants()
                .iter()
                .filter(|other| **other == Algorithm::Xxh3 || other.find_command().is_some())
                .filter_map(|other| Some(other.to_possible_value()?.get_name().to_string()))
                .collect();
            return Err(format!(
                "--verify cannot compute {} here: it needs {} with support for it; \
                 this system has {}",
                algorithm.name(),
                programs.join(" or "),
                usable.join(", ")
            ));
        }
        Ok(Self {
            algorithm,
            command,
            verified: Arc::default(),
        })
    }

    /// How many files were found to be equal since the last call, and by which
    /// algorithm.
    pub fn summary(&self) -> Option<String> {
        let name = self.algorithm.name();
        match self.verified.swap(0, Ordering::Relaxed) {
            0 => None,
            1 => Some(format!("verified 1 file with {name}")),
            count => Some(format!("verified {count} files with {name}")),
        }
    }

    /// Fail if `source` or `destination` cannot be read twice. An absent
    /// destination is fine.
    pub fn refuse_streams(&self, source: &Path, destination: &Path) -> CopyResult<()> {
        let is_stream = |path: &Path| path.metadata().is_ok_and(|found| !found.is_file());
        if is_stream(source) || is_stream(destination) && !destination.is_dir() {
            return Err(CopyError::refused(
                source,
                destination,
                io::ErrorKind::Unsupported,
                "only the copy of a regular file to a regular file can be verified",
            ));
        }
        Ok(())
    }

    /// Fail unless `destination` has the content of `source`.
    pub fn compare(&self, source: &Path, destination: &Path, abort: &AtomicBool) -> CopyResult<()> {
        let refuse = |kind, reason| CopyError::refused(source, destination, kind, reason);
        let failed = |error: io::Error| {
            let reason = format!("copied, but could not be verified: {error}");
            refuse(error.kind(), reason)
        };
        let copy = File::open(destination).map_err(failed)?;
        forget_cached(&copy).map_err(failed)?;
        let size = copy.metadata().map_err(failed)?.len();
        let (of_source, of_copy) = if size >= PARALLEL_MIN {
            std::thread::scope(|scope| {
                let other = scope.spawn(|| self.digest(File::open(source)?, abort));
                let of_copy = self.digest(copy, abort);
                let of_source = other
                    .join()
                    .unwrap_or_else(|_| Err(io::Error::other("the checksum thread failed")));
                (of_source, of_copy)
            })
        } else {
            let of_source = File::open(source).and_then(|file| self.digest(file, abort));
            (of_source, self.digest(copy, abort))
        };
        if abort.load(Ordering::Relaxed) {
            return Err(CopyError::interrupted());
        }
        if of_source.map_err(failed)? != of_copy.map_err(failed)? {
            let name = self.algorithm.name();
            let reason = format!("the copy differs from the source: other {name} checksum");
            return Err(refuse(io::ErrorKind::InvalidData, reason));
        }
        self.verified.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn digest(&self, file: File, abort: &AtomicBool) -> io::Result<String> {
        match self.command {
            Some(command) => {
                let digest = digest_with(command, file.into(), abort)?;
                if digest.len() == self.algorithm.of_nothing().len() {
                    Ok(digest)
                } else {
                    Err(io::Error::other(format!("`{command}` gave no checksum")))
                }
            }
            None => xxh3(file, abort).map(|digest| format!("{digest:016x}")),
        }
    }
}

/// The built-in checksum of everything in `file`.
pub fn xxh3(mut file: impl Read, abort: &AtomicBool) -> io::Result<u64> {
    let mut hasher = Xxh3::new();
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        if abort.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match file.read(&mut buffer) {
            Ok(0) => return Ok(hasher.digest()),
            Ok(count) => hasher.update(&buffer[..count]),
            // A signal arrived; `abort` tells whether it was one to stop.
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

/// The checksum that `command` prints for `input`, in lowercase. The program is
/// ended when `abort` is set.
fn digest_with(command: &str, input: Stdio, abort: &AtomicBool) -> io::Result<String> {
    let mut words = command.split(' ');
    let program = words.next().unwrap_or_default();
    let mut child = Command::new(program)
        .args(words)
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // The one line that it prints fits into the pipe, so it never waits for us.
    let mut pause = Duration::from_micros(100);
    while child.try_wait()?.is_none() {
        if abort.load(Ordering::Relaxed) {
            child.kill()?;
            child.wait()?;
            return Err(io::ErrorKind::Interrupted.into());
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!("`{command}`: {}", output.status)));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let digest = text.split_whitespace().next().unwrap_or_default();
    if digest.is_empty() || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(io::Error::other(format!("`{command}` gave no checksum")));
    }
    Ok(digest.to_ascii_lowercase())
}

/// Make the next read of `file` come from the storage, not from memory, where
/// the system allows it.
///
/// # Errors
/// The storage could not take the data. Memory may still hold it unharmed, so a
/// comparison would not notice.
fn forget_cached(file: &File) -> io::Result<()> {
    supported(file.sync_all())?;
    #[cfg(target_os = "linux")]
    {
        use nix::fcntl::{PosixFadviseAdvice, posix_fadvise};
        // Only advice: without it the comparison still works.
        let _ = posix_fadvise(file, 0, 0, PosixFadviseAdvice::POSIX_FADV_DONTNEED);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn the_checksums_of_no_data_are_well_formed() {
        for algorithm in Algorithm::value_variants() {
            let digest = algorithm.of_nothing();
            assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()), "{digest}");
            assert!(digest.len().is_power_of_two() || [40, 56, 96].contains(&digest.len()));
        }
        let digest = xxh3(io::empty(), &AtomicBool::new(false)).unwrap();
        assert_eq!(format!("{digest:016x}"), Algorithm::Xxh3.of_nothing());
    }

    #[test]
    fn a_program_that_gives_no_checksum_is_not_used() {
        for command in ["true", "false", "copy-test-no-such-program"] {
            assert!(digest_with(command, Stdio::null(), &AtomicBool::new(false)).is_err());
        }
    }

    #[test]
    fn a_program_is_ended_when_the_user_stops() {
        let start = Instant::now();
        let result = digest_with("sleep 30", Stdio::null(), &AtomicBool::new(true));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
