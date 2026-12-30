// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every combination of a small world of files, not a sample of it.
//!
//! What `copy` and `move` may destroy depends on a few things only: what the
//! source is, what is at the destination and how the two are related, whether
//! overwriting was agreed to, and one more option. Each combination runs the
//! real program, and the files before and after are compared with rules that
//! hold for all of them. The world holds these entries:
//!
//! - `s`, the source, and `d`, the destination, in every state below;
//! - `f`, a file, and `e`, a directory holding `k`, which links lead to.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};
use tempfile::TempDir;

/// A program that takes longer than this, in seconds, hangs.
const LIMIT: libc::c_uint = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Missing,
    File,
    Fifo,
    HardLinkToF,
    LinkToFile,
    LinkToDirectory,
    LinkToNothing,
    EmptyDirectory,
    /// Holds `x`, a link `l` to `f`, and `h`, a hard link to `x`.
    Directory,
}

const SOURCES: [Source; 9] = [
    Source::Missing,
    Source::File,
    Source::Fifo,
    Source::HardLinkToF,
    Source::LinkToFile,
    Source::LinkToDirectory,
    Source::LinkToNothing,
    Source::EmptyDirectory,
    Source::Directory,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Missing,
    File,
    /// `d`, with an older backup `d~`.
    FileAndBackup,
    HardLinkToSource,
    LinkToSource,
    LinkToFile,
    LinkToDirectory,
    LinkToNothing,
    EmptyDirectory,
    /// `d/s` is a file.
    HoldsFile,
    /// `d/s` is a symlink to the source.
    HoldsLinkToSource,
    /// `d/s` is a hard link to the source.
    HoldsHardLinkToSource,
    /// `d/s` is a directory with its own `x` and `y`.
    HoldsDirectory,
    /// `d/s/x` is a symlink to `x` in the source.
    HoldsLinkIntoSource,
    /// `d/s/x` is a directory, where the source has a file.
    HoldsDirectoryForFile,
}

const TARGETS: [Target; 15] = [
    Target::Missing,
    Target::File,
    Target::FileAndBackup,
    Target::HardLinkToSource,
    Target::LinkToSource,
    Target::LinkToFile,
    Target::LinkToDirectory,
    Target::LinkToNothing,
    Target::EmptyDirectory,
    Target::HoldsFile,
    Target::HoldsLinkToSource,
    Target::HoldsHardLinkToSource,
    Target::HoldsDirectory,
    Target::HoldsLinkIntoSource,
    Target::HoldsDirectoryForFile,
];

/// Whether `options`, one or two of them, include `one`.
fn has(options: &str, one: &str) -> bool {
    options.split_whitespace().any(|option| option == one)
}

/// How the paths are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `s d`
    Plain,
    /// `-t d s`
    Into,
    /// `s f d`
    Several,
}

const FORMS: [Form; 3] = [Form::Plain, Form::Into, Form::Several];

const CONSENTS: [&str; 4] = ["", "--yes", "-n", "--dry-run"];

const COPY_OPTIONS: [&str; 16] = [
    "",
    "-f",
    "-b",
    "-u",
    "--remove-destination",
    "--resume",
    "-L",
    "-H",
    "-p=all",
    "-a",
    "-l",
    "-s=absolute",
    "--attributes-only",
    "--parents",
    "-e=x",
    "--verify",
];

const MOVE_OPTIONS: [&str; 6] = ["", "-f", "-b", "-u", "-e=x", "--verify"];

#[derive(Debug, Clone, Copy)]
struct Case {
    program: &'static str,
    source: Source,
    target: Target,
    form: Form,
    consent: &'static str,
    recursive: bool,
    option: &'static str,
    /// `d` is on another file system than `s`.
    apart: bool,
}

/// An entry of the world. Contents are unique, so data can be followed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    File(String),
    Link(PathBuf),
    Directory,
    Other,
}

type World = BTreeMap<PathBuf, Entry>;

fn entry(path: &Path) -> Option<Entry> {
    let kind = fs::symlink_metadata(path).ok()?.file_type();
    Some(if kind.is_symlink() {
        Entry::Link(fs::read_link(path).expect("link"))
    } else if kind.is_dir() {
        Entry::Directory
    } else if kind.is_file() {
        Entry::File(fs::read_to_string(path).expect("file"))
    } else {
        Entry::Other
    })
}

fn look(root: &Path, world: &mut World) {
    for found in fs::read_dir(root).expect("directory") {
        let path = found.expect("entry").path();
        // Not even readable: a directory has lost its permissions.
        let found = entry(&path).unwrap_or(Entry::Other);
        let is_directory = found == Entry::Directory;
        world.insert(path.clone(), found);
        if is_directory {
            look(&path, world);
        }
    }
}

struct Place {
    near: TempDir,
    far: Option<TempDir>,
}

impl Place {
    fn s(&self) -> PathBuf {
        self.near.path().join("s")
    }

    fn f(&self) -> PathBuf {
        self.near.path().join("f")
    }

    fn e(&self) -> PathBuf {
        self.near.path().join("e")
    }

    fn d(&self) -> PathBuf {
        self.far.as_ref().unwrap_or(&self.near).path().join("d")
    }

    fn world(&self) -> World {
        let mut world = World::new();
        for root in std::iter::once(&self.near).chain(&self.far) {
            look(root.path(), &mut world);
        }
        world
    }
}

fn write_old(path: &Path, text: &str) {
    fs::write(path, text).expect("write");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let file = fs::File::options().write(true).open(path).expect("open");
    file.set_modified(old).expect("time");
}

/// Build the world of a case, or nothing if that world cannot exist.
fn build(case: &Case, near: &Path, far: &Path) -> Option<Place> {
    let place = Place {
        near: TempDir::new_in(near).expect("temp dir"),
        far: case.apart.then(|| TempDir::new_in(far).expect("temp dir")),
    };
    let (s, d, f, e) = (place.s(), place.d(), place.f(), place.e());
    write_old(&f, "of f");
    fs::create_dir(&e).expect("mkdir");
    fs::write(e.join("k"), "of k").expect("write");

    match case.source {
        Source::Missing => {}
        Source::File => fs::write(&s, "of s").expect("write"),
        Source::Fifo => {
            nix::unistd::mkfifo(&s, nix::sys::stat::Mode::S_IRWXU).expect("mkfifo");
        }
        Source::HardLinkToF => fs::hard_link(&f, &s).expect("link"),
        Source::LinkToFile => symlink(&f, &s).expect("symlink"),
        Source::LinkToDirectory => symlink(&e, &s).expect("symlink"),
        Source::LinkToNothing => symlink("nothing", &s).expect("symlink"),
        Source::EmptyDirectory => fs::create_dir(&s).expect("mkdir"),
        Source::Directory => {
            fs::create_dir(&s).expect("mkdir");
            fs::write(s.join("x"), "of x").expect("write");
            fs::hard_link(s.join("x"), s.join("h")).expect("link");
            symlink(&f, s.join("l")).expect("symlink");
        }
    }

    let inside = d.join("s");
    let holds = |what: &dyn Fn(&Path)| {
        fs::create_dir(&d).expect("mkdir");
        what(&inside);
    };
    // Same length as the source, so that a comparison of sizes is not enough.
    match case.target {
        Target::Missing => {}
        Target::File => write_old(&d, "of d"),
        Target::FileAndBackup => {
            write_old(&d, "of d");
            write_old(&d.with_file_name("d~"), "of ~");
        }
        Target::HardLinkToSource => {
            if case.apart || !s.is_file() || s.is_symlink() {
                return None;
            }
            fs::hard_link(&s, &d).expect("link");
        }
        Target::LinkToSource => symlink(&s, &d).expect("symlink"),
        Target::LinkToFile => symlink(&f, &d).expect("symlink"),
        Target::LinkToDirectory => symlink(&e, &d).expect("symlink"),
        Target::LinkToNothing => symlink("nowhere", &d).expect("symlink"),
        Target::EmptyDirectory => fs::create_dir(&d).expect("mkdir"),
        Target::HoldsFile => holds(&|at| write_old(at, "of i")),
        Target::HoldsLinkToSource => holds(&|at| symlink(&s, at).expect("symlink")),
        Target::HoldsHardLinkToSource => {
            if case.apart || !s.is_file() || s.is_symlink() {
                return None;
            }
            holds(&|at| fs::hard_link(&s, at).expect("link"));
        }
        Target::HoldsDirectory => holds(&|at| {
            fs::create_dir(at).expect("mkdir");
            write_old(&at.join("x"), "of X");
            write_old(&at.join("y"), "of Y");
        }),
        Target::HoldsLinkIntoSource => holds(&|at| {
            fs::create_dir(at).expect("mkdir");
            symlink(s.join("x"), at.join("x")).expect("symlink");
        }),
        Target::HoldsDirectoryForFile => holds(&|at| {
            fs::create_dir_all(at.join("x")).expect("mkdir");
            write_old(&at.join("x/z"), "of z");
        }),
    }
    Some(place)
}

fn arguments(case: &Case, place: &Place) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    if case.recursive {
        args.push("-r".into());
    }
    args.extend(
        [case.consent, case.option]
            .iter()
            .flat_map(|words| words.split_whitespace())
            .map(Into::into),
    );
    let (s, f, d) = (place.s().into(), place.f().into(), place.d().into());
    match case.form {
        Form::Plain => args.extend([s, d]),
        Form::Into => args.extend(["-t".into(), d, s]),
        Form::Several => args.extend([s, f, d]),
    }
    args
}

/// Run a program without a terminal. Returns its exit code and messages.
fn run(program: impl AsRef<OsStr>, args: &[std::ffi::OsString], dir: &Path) -> (i32, String) {
    let mut command = Command::new(program);
    command
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .env_remove("AI_AGENT")
        .env_remove("AGENT")
        .env_remove("CI")
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // SAFETY: `alarm` may be called between fork and exec, and touches no memory.
    // The timer stays set in the new program and ends it if it hangs.
    unsafe {
        command.pre_exec(|| {
            libc::alarm(LIMIT);
            Ok(())
        });
    }
    let output = command.output().expect("program runs");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Where the links at `path` finally led in the world before.
fn follow(before: &World, path: &Path) -> PathBuf {
    match before.get(path) {
        Some(Entry::Link(target)) => follow(before, target),
        _ => path.to_path_buf(),
    }
}

/// Whether what was at `from` in the world before is now at `to`, seen through
/// links, as a person who opens the files sees it. A directory may hold more.
fn arrived(before: &World, from: &Path, to: &Path, left_out: Option<&str>) -> bool {
    let Some(old) = before.get(from) else {
        return false;
    };
    match old {
        Entry::File(text) => fs::read_to_string(to).is_ok_and(|found| found == *text),
        Entry::Other => fs::metadata(to).is_ok_and(|found| found.file_type().is_fifo()),
        Entry::Link(target) => {
            entry(to).as_ref() == Some(old)
                // Links may be followed, or be links to the source itself.
                || fs::read_link(to).is_ok_and(|found| found == from)
                || before.contains_key(target) && arrived(before, target, to, left_out)
        }
        Entry::Directory => {
            to.is_dir()
                && before
                    .keys()
                    .filter(|path| path.parent() == Some(from))
                    .filter(|path| path.file_name() != left_out.map(OsStr::new))
                    .all(|path| {
                        let name = path.file_name().expect("name");
                        arrived(before, path, &to.join(name), left_out)
                    })
        }
    }
}

/// Whether `copy` takes `source` for a directory, and not for a link to one.
fn copies_directory(case: &Case, before: &World, source: &Path) -> bool {
    let follows = has(case.option, "-L") || has(case.option, "-H");
    // `-l` links what a link leads to, unless `-a` keeps the links.
    let links = has(case.option, "-l") && !has(case.option, "-a");
    before.get(source) == Some(&Entry::Directory) || follows || links
}

/// The rules. Returns what is wrong.
fn judge(case: &Case, place: &Place, before: &World, status: i32) -> Result<(), String> {
    let after = place.world();
    let (s, d) = (place.s(), place.d());
    let moves = case.program == "move";
    let mut sources = vec![s.clone()];
    if case.form == Form::Several {
        sources.push(place.f());
    }
    let is_source = |path: &Path| sources.iter().any(|source| path.starts_with(source));

    if !(0..=5).contains(&status) {
        return Err("exit code outside the documented ones, or it hangs".into());
    }
    // A refusal and a dry run change nothing at all.
    if (status == 2 || case.consent == "--dry-run") && *before != after {
        return Err("something changed".into());
    }
    if case.consent == "--dry-run" {
        return Ok(());
    }

    // Where each source goes. `--parents` keeps the whole path of the source.
    let real_d = follow(before, &d);
    let into = before.get(&real_d) == Some(&Entry::Directory);
    let place_of = |source: &Path| {
        if has(case.option, "--parents") {
            d.join(source.strip_prefix("/").expect("absolute"))
        } else if into
            || !moves
                && before.get(&follow(before, source)) == Some(&Entry::Directory)
                && copies_directory(case, before, source)
        {
            // Unlike GNU cp, `copy` puts a directory inside `d` also when
            // there is no `d` yet.
            d.join(source.file_name().expect("name"))
        } else {
            d.clone()
        }
    };
    let goals: Vec<PathBuf> = sources.iter().map(|source| place_of(source)).collect();

    // Files that may change: the goals and, for `copy`, what links there lead to.
    let real = |goal: &PathBuf| match goal.strip_prefix(&d) {
        Ok(rest) if into => real_d.join(rest),
        _ => goal.clone(),
    };
    let goals: Vec<PathBuf> = goals.iter().map(real).collect();
    let mut may_change = goals.clone();
    if !moves {
        let through: Vec<PathBuf> = before
            .iter()
            .filter(|(path, _)| may_change.iter().any(|goal| path.starts_with(goal)))
            .filter(|(_, found)| matches!(found, Entry::Link(_)))
            .map(|(path, _)| follow(before, path))
            .collect();
        may_change.extend(through);
    }

    for (path, old) in before {
        let now = after.get(path);
        if now == Some(old) {
            continue;
        }
        let taken = moves && is_source(path) && now.is_none();
        if is_source(path) && !taken {
            return Err(format!("source {path:?} became {now:?}"));
        }
        if taken {
            continue; // Its data is looked for below.
        }
        if case.consent != "--yes" {
            return Err(format!(
                "{path:?} was {old:?} and became {now:?} without a yes"
            ));
        }
        let is_backup = has(case.option, "-b") && path.to_string_lossy().ends_with('~');
        if !is_backup && !may_change.iter().any(|goal| path.starts_with(goal)) {
            return Err(format!("{path:?} became {now:?}, but is not a destination"));
        }
        // A backup keeps the data that is replaced.
        if has(case.option, "-b")
            && !is_backup
            && let Entry::File(text) = old
            && !after
                .values()
                .any(|found| *found == Entry::File(text.clone()))
        {
            return Err(format!("the data of {path:?} has no backup"));
        }
    }

    // Nothing unexpected is left behind, such as a temporary file.
    for path in after.keys().filter(|path| !before.contains_key(*path)) {
        let expected = may_change.iter().any(|goal| {
            path.starts_with(goal)
                || goal.starts_with(path)
                || has(case.option, "-b")
                    && path
                        .to_string_lossy()
                        .starts_with(&format!("{}~", goal.display()))
        }) || has(case.option, "-b") && path.to_string_lossy().ends_with('~');
        if !expected {
            return Err(format!("{path:?} was left behind"));
        }
    }

    let left_out = (has(case.option, "-e=x")).then_some("x");
    for (source, goal) in sources.iter().zip(&goals) {
        if !before.contains_key(source) {
            if status == 0 {
                return Err(format!("success, but {source:?} does not exist"));
            }
            continue;
        }
        let all_arrived = || arrived(before, source, goal, left_out);
        if moves {
            // Every single entry of the source is still there, or has arrived.
            for path in before.keys().filter(|path| path.starts_with(source)) {
                let to = goal.join(path.strip_prefix(source).expect("prefix"));
                let to = if path == source { goal.clone() } else { to };
                if after.get(path) != before.get(path) && !arrived(before, path, &to, None) {
                    return Err(format!("{path:?} is lost"));
                }
            }
            if status == 0
                && case.consent != "-n"
                && !has(case.option, "-u")
                && (!all_arrived() || left_out.is_none() && after.contains_key(source))
            {
                return Err(format!("success, but {source:?} was not moved"));
            }
        } else if status == 0
            && case.consent != "-n"
            && !["--attributes-only", "-u"]
                .iter()
                .any(|one| has(case.option, one))
            && !all_arrived()
        {
            return Err(format!("success, but {source:?} is not at {goal:?}"));
        }
    }
    Ok(())
}

/// Call `check` for every case, on all processors, and report what fails.
fn check_all(cases: &[Case], check: impl Fn(&Case) -> Result<bool, String> + Sync) {
    let next = AtomicUsize::new(0);
    let checked = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match check(case) {
                        Ok(ran) => {
                            checked.fetch_add(usize::from(ran), Ordering::Relaxed);
                        }
                        Err(what) => failures
                            .lock()
                            .expect("lock")
                            .push(format!("{case:?}\n    {what}")),
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().expect("lock");
    eprintln!("{} cases checked", checked.into_inner());
    assert!(
        failures.is_empty(),
        "{} cases failed:\n{}",
        failures.len(),
        failures
            .iter()
            .take(std::env::var("SHOW").map_or(20, |n| n.parse().expect("number")))
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

fn cases(program: &'static str, apart: bool) -> Vec<Case> {
    if program == "copy" {
        cases_with(program, apart, &COPY_OPTIONS)
    } else {
        cases_with(program, apart, &MOVE_OPTIONS)
    }
}

/// Two options at once.
fn pairs(options: &[&'static str]) -> Vec<&'static str> {
    let options = &options[1..];
    let mut pairs = Vec::new();
    for (index, first) in options.iter().enumerate() {
        for second in &options[index + 1..] {
            // Lives as long as the test, which is what a `Case` needs.
            pairs.push(&*format!("{first} {second}").leak());
        }
    }
    pairs
}

fn cases_with(program: &'static str, apart: bool, options: &[&'static str]) -> Vec<Case> {
    let copies = program == "copy";
    let mut cases = Vec::new();
    for source in SOURCES {
        for target in TARGETS {
            for form in FORMS {
                for consent in CONSENTS {
                    for &option in options {
                        for recursive in [false, true] {
                            if recursive && !copies {
                                continue; // `move` has no `-r`.
                            }
                            if source == Source::Fifo && copies && !recursive && !has(option, "-a")
                            {
                                // Copies what comes out of the pipe, so it waits
                                // for a writer. Tested in `tests/streams.rs`.
                                continue;
                            }
                            cases.push(Case {
                                program,
                                source,
                                target,
                                form,
                                consent,
                                recursive,
                                option,
                                apart,
                            });
                        }
                    }
                }
            }
        }
    }
    cases
}

fn program(case: &Case) -> &'static str {
    match case.program {
        "copy" => env!("CARGO_BIN_EXE_copy"),
        _ => env!("CARGO_BIN_EXE_move"),
    }
}

/// Run one case and apply the rules. `false` means its world cannot exist.
fn check(case: &Case, near: &Path, far: &Path) -> Result<bool, String> {
    let Some(place) = build(case, near, far) else {
        return Ok(false);
    };
    let before = place.world();
    let args = arguments(case, &place);
    let (status, messages) = run(program(case), &args, place.near.path());
    judge(case, &place, &before, status)
        .map(|()| true)
        .map_err(|what| format!("exit {status}: {what}\n    {}", messages.trim_end()))
}

/// Directories to work in. The first is in memory where possible, for speed.
/// They are on different file systems, or there is only one.
fn file_systems() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let device = |path: &Path| fs::metadata(path).expect("metadata").dev();
    for path in [
        "/dev/shm".into(),
        std::env::temp_dir(),
        env!("CARGO_TARGET_TMPDIR").into(),
    ] {
        if TempDir::new_in(&path).is_ok() && found.iter().all(|old| device(old) != device(&path)) {
            found.push(path);
        }
    }
    found
}

#[test]
fn copy_keeps_the_rules_in_every_case() {
    // Verifies: CPY-SRS-001, CPY-SRS-002, CPY-SRS-025, CPY-SRS-040, CPY-SRS-050
    let near = &file_systems()[0];
    check_all(&cases("copy", false), |case| check(case, near, near));
}

#[test]
fn move_keeps_the_rules_in_every_case() {
    // Verifies: CPY-SRS-021, CPY-SRS-050
    let near = &file_systems()[0];
    check_all(&cases("move", false), |case| check(case, near, near));
}

#[test]
fn move_between_file_systems_keeps_the_rules_in_every_case() {
    // Verifies: CPY-SRS-022
    let [near, far, ..] = &file_systems()[..] else {
        eprintln!("NOT CHECKED: there is no second file system to write to");
        return;
    };
    check_all(&cases("move", true), |case| check(case, near, far));
}

/// About ten minutes: `cargo test --release --test exhaustive -- --ignored`.
#[test]
#[ignore = "takes minutes; run it when the planner, overwrite or move code changes"]
fn copy_keeps_the_rules_with_two_options() {
    let near = &file_systems()[0];
    let cases = cases_with("copy", false, &pairs(&COPY_OPTIONS));
    check_all(&cases, |case| check(case, near, near));
}

#[test]
#[ignore = "takes minutes; run it when the planner, overwrite or move code changes"]
fn move_keeps_the_rules_with_two_options() {
    let [near, far, ..] = &file_systems()[..] else {
        panic!("this needs a second file system to write to");
    };
    for apart in [false, true] {
        let cases = cases_with("move", apart, &pairs(&MOVE_OPTIONS));
        check_all(&cases, |case| check(case, near, far));
    }
}
