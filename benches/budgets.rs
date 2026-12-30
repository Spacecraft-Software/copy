// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Measures the budgets of `doc/requirements.toml` on this machine and fails
//! when less than a tenth of one is left: `cargo bench --bench budgets`. The
//! ceilings hold for the reference machine that is named there.

// Verifies: CPY-SRS-062, CPY-SRS-063, CPY-SRS-064, CPY-SRS-065, CPY-SRS-066, CPY-SRS-067

use copy::cli::args::CLIArgs;
use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::mem::MaybeUninit;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// Set in the child process that counts its allocations.
const COUNT: &str = "COPY_BUDGET_COUNT";
const RUNS: usize = 11;

struct Counter;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator with the arguments
// unchanged, so its guarantees are those of `System`.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller keeps the contract of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `System` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `pointer` came from `System` with this layout.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counter = Counter;

/// One run of a program: seconds, and the most memory it held, in MiB.
fn run(program: &str, args: &[&str], dir: &Path) -> (f64, f64) {
    let start = Instant::now();
    #[expect(clippy::zombie_processes, reason = "`wait4` below waits for it")]
    let child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .expect("spawn");
    let mut status = 0;
    let mut usage = MaybeUninit::<libc::rusage>::zeroed();
    let pid = libc::pid_t::try_from(child.id()).expect("pid");
    // SAFETY: both pointers are valid for writing during the call, and nobody
    // else waits for this child. All-zero bytes are a valid `rusage`.
    let usage = unsafe {
        assert_eq!(
            libc::wait4(pid, &raw mut status, 0, usage.as_mut_ptr()),
            pid
        );
        usage.assume_init()
    };
    let seconds = start.elapsed().as_secs_f64();
    let status = std::process::ExitStatus::from_raw(status);
    assert!(status.success(), "{program} {args:?}: {status}");
    (seconds, usage.ru_maxrss as f64 / 1024.0)
}

/// Prints one budget and returns whether enough of it is left.
fn report(id: &str, what: &str, unit: &str, ceiling: f64, mut values: Vec<f64>) -> bool {
    values.sort_by(f64::total_cmp);
    let median = values[values.len() / 2];
    let margin = (ceiling - median) / ceiling * 100.0;
    let band = match margin {
        25.0.. => "green",
        10.0.. => "amber",
        _ => "RED",
    };
    println!(
        "{id}  {what:<32} {median:>9.2} of {ceiling} {unit}  ({:.2} to {:.2})  {margin:.0}% margin, {band}",
        values[0],
        values[values.len() - 1]
    );
    margin >= 10.0
}

/// The workload of both speed budgets, and the largest amount of memory.
fn repeat(args: &[&str], dir: &Path) -> (Vec<f64>, Vec<f64>) {
    let copy = env!("CARGO_BIN_EXE_copy");
    // The first run only fills the caches.
    (0..=RUNS)
        .map(|_| {
            let result = run(copy, args, dir);
            let target = dir.join("d");
            if target.is_dir() {
                fs::remove_dir_all(target).expect("remove");
            } else {
                fs::remove_file(target).expect("remove");
            }
            result
        })
        .skip(1)
        .unzip()
}

fn main() -> ExitCode {
    if let Some(file) = std::env::var_os(COUNT) {
        let code = copy::cli::run::main::<CLIArgs>();
        let count = ALLOCATIONS.load(Ordering::Relaxed);
        fs::write(file, count.to_string()).expect("write");
        return code;
    }

    let dir = tempfile::tempdir_in("/dev/shm").expect("a tmpfs");
    let dir = dir.path();
    let mut is_ok = true;

    for (name, program) in [
        ("program file of copy", env!("CARGO_BIN_EXE_copy")),
        ("program file of move", env!("CARGO_BIN_EXE_move")),
    ] {
        let stripped = dir.join("stripped");
        let status = Command::new("strip")
            .arg("-o")
            .arg(&stripped)
            .arg(program)
            .status();
        assert!(status.expect("strip").success());
        let size = fs::metadata(&stripped).expect("metadata").len() as f64;
        is_ok &= report("CPY-SRS-062", name, "MiB", 5.0, vec![size / 1048576.0]);
    }

    fs::write(dir.join("byte"), "x").expect("write");
    let (seconds, _) = repeat(&["byte", "d"], dir);
    let millis = seconds.iter().map(|s| s * 1000.0).collect();
    is_ok &= report("CPY-SRS-063", "one byte", "ms", 10.0, millis);

    let data = vec![b'x'; 4096];
    for directory in 0..100 {
        let directory = dir.join(format!("tree/{directory}"));
        fs::create_dir_all(&directory).expect("mkdir");
        for file in 0..100 {
            fs::write(directory.join(file.to_string()), &data).expect("write");
        }
    }
    let (seconds, memory) = repeat(&["-r", "tree", "d"], dir);
    is_ok &= report("CPY-SRS-064", "memory for the tree", "MiB", 64.0, memory);
    is_ok &= report("CPY-SRS-065", "10,000 files of 4 KiB", "s", 1.0, seconds);

    let block = vec![b'x'; 1 << 20];
    let mut file = fs::File::create(dir.join("file")).expect("create");
    for _ in 0..1024 {
        std::io::Write::write_all(&mut file, &block).expect("write");
    }
    let (seconds, _) = repeat(&["file", "d"], dir);
    is_ok &= report("CPY-SRS-066", "one file of 1 GiB", "s", 1.0, seconds);

    let count = dir.join("count");
    let status = Command::new(std::env::current_exe().expect("exe"))
        .args(["byte", "d"])
        .current_dir(dir)
        .env_clear()
        .env(COUNT, &count)
        .status();
    assert!(status.expect("spawn").success());
    let count = fs::read_to_string(count)
        .expect("read")
        .parse()
        .expect("number");
    is_ok &= report(
        "CPY-SRS-067",
        "allocations for one byte",
        "calls",
        10_000.0,
        vec![count],
    );

    if is_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
