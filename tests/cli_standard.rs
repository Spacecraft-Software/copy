// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Output, exit codes and self-description, for people, scripts and agents
//! (PRD R-502 to R-510).

use nix::pty::openpty;
use serde_json::Value;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const BOTH: [&str; 2] = ["copy", "move"];
/// What a real harness sets. The value is a name, not `1`.
const AGENT: (&str, &str) = ("AI_AGENT", "claude-code_2-1-218_agent");

fn command(binary: &str, dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(match binary {
        "copy" => env!("CARGO_BIN_EXE_copy"),
        _ => env!("CARGO_BIN_EXE_move"),
    });
    command
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("home/.config"))
        .stdin(Stdio::null())
        .current_dir(dir)
        .args(args);
    for name in [
        "AI_AGENT",
        "AGENT",
        "CI",
        "NO_COLOR",
        "FORCE_COLOR",
        "CLICOLOR",
    ] {
        command.env_remove(name);
    }
    command
}

fn run(binary: &str, dir: &TempDir, args: &[&str]) -> Output {
    command(binary, dir.path(), args)
        .output()
        .expect("binary runs")
}

fn run_with(env: (&str, &str), binary: &str, dir: &TempDir, args: &[&str]) -> Output {
    command(binary, dir.path(), args)
        .env(env.0, env.1)
        .output()
        .expect("binary runs")
}

fn out(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("UTF-8")
}

fn err(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("UTF-8")
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
}

/// Files `a` (new) and `b` (old), and directory `tree` with `x` and a link.
fn fixture() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::write(path.join("a"), "new").expect("write");
    fs::write(path.join("b"), "old").expect("write");
    fs::create_dir(path.join("tree")).expect("mkdir");
    fs::write(path.join("tree/x"), "data").expect("write");
    symlink("x", path.join("tree/link")).expect("symlink");
    dir
}

/// Names and contents of everything below `dir`.
fn snapshot(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).expect("list") {
        let path = entry.expect("entry").path();
        let kind = path.symlink_metadata().expect("stat").file_type();
        if kind.is_dir() {
            found.push(path.display().to_string());
            found.extend(snapshot(&path));
        } else {
            let content = fs::read(&path).unwrap_or_default();
            found.push(format!("{} {kind:?} {content:?}", path.display()));
        }
    }
    found.sort();
    found
}

/// Check `value` against the parts of JSON Schema that `schema` uses.
fn check(schema: &Value, value: &Value, at: &str) {
    if let Some(expected) = schema.get("type") {
        let actual = match value {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "integer",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        let fits = match expected {
            Value::Array(types) => types.iter().any(|name| name == actual),
            name => name == actual,
        };
        assert!(fits, "{at}: {value} is not {expected}");
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        assert!(choices.contains(value), "{at}: {value} not in {choices:?}");
    }
    for name in schema["required"].as_array().into_iter().flatten() {
        let name = name.as_str().expect("name");
        assert!(value.get(name).is_some(), "{at}: {name} is missing");
    }
    if let Some(object) = value.as_object()
        && let Some(properties) = schema.get("properties")
    {
        for (name, value) in object {
            let schema = properties
                .get(name)
                .unwrap_or_else(|| panic!("{at}: {name} is not in the schema"));
            check(schema, value, &format!("{at}.{name}"));
        }
    }
    if let (Some(items), Some(values)) = (schema.get("items"), value.as_array()) {
        for value in values {
            check(items, value, &format!("{at}[]"));
        }
    }
}

fn output_schema(command_path: &[&str]) -> Value {
    let dir = fixture();
    let (binary, rest) = command_path.split_first().expect("a command");
    let output = run(binary, &dir, &[&["schema", binary], rest].concat());
    let schema = json(&out(&output));
    if rest.is_empty() {
        return schema["commands"][0]["output_schema"].clone();
    }
    schema["output_schema"].clone()
}

#[test]
fn json_output_matches_the_published_schema() {
    // Verifies: CPY-SRS-042
    let cases: [(&[&str], &[&str]); 8] = [
        (&["copy"], &["-r", "a", "tree", "dst"]),
        (&["copy"], &["-rv", "a", "tree", "dst"]),
        (&["copy"], &["--dry-run", "-r", "a", "tree", "dst"]),
        (&["move"], &["-v", "a", "tree", "dst"]),
        (&["move"], &["--dry-run", "a", "b"]),
        (&["copy", "config", "init"], &["config", "init"]),
        (&["copy", "config", "show"], &["config", "show"]),
        (&["copy", "config", "path"], &["config", "path"]),
    ];
    for (path, args) in cases {
        let dir = fixture();
        fs::create_dir(dir.path().join("dst")).expect("mkdir");
        let output = run(path[0], &dir, &[&["--json"], args].concat());
        assert_eq!(output.status.code(), Some(0), "{args:?}: {}", err(&output));
        let text = out(&output);
        assert_eq!(text.lines().count(), 1, "compact: {text}");
        let result = json(&text);
        let metadata = &result["metadata"];
        assert_eq!(metadata["tool"], path[0]);
        assert_eq!(metadata["version"], env!("CARGO_PKG_VERSION"));
        let time = metadata["timestamp"].as_str().expect("timestamp");
        assert!(time.len() == 20 && time.ends_with('Z'), "{time}");
        let is_dry_run = args.contains(&"--dry-run");
        assert_eq!(metadata.get("dry_run").is_some(), is_dry_run, "{args:?}");
        check(&output_schema(path), &result["data"], &format!("{args:?}"));
    }
}

#[test]
fn the_result_says_what_was_done() {
    let dir = fixture();
    let output = run("copy", &dir, &["--json", "--yes", "-v", "a", "b"]);
    let data = &json(&out(&output))["data"];
    assert_eq!(data["files"], 1);
    assert_eq!(data["bytes_total"], 3);
    assert_eq!(data["overwritten"], 1);
    assert_eq!(data["actions"][0]["action"], "copy");
    assert_eq!(data["actions"][0]["overwrites"], true);

    let output = run("copy", &dir, &["--json", "-n", "a", "b"]);
    let data = &json(&out(&output))["data"];
    assert_eq!((&data["files"], &data["skipped"]), (&0.into(), &1.into()));
    assert!(data.get("actions").is_none(), "only listed on request");

    let output = run("move", &dir, &["--json", "--yes", "-v", "a", "b"]);
    let data = &json(&out(&output))["data"];
    assert_eq!(
        (&data["moved"], &data["overwritten"]),
        (&1.into(), &1.into())
    );
    assert_eq!(data["actions"][0]["action"], "rename");
}

#[test]
fn every_format_works() {
    let dir = fixture();
    let dry = |format: &str, more: &[&str]| {
        let args = [&["--dry-run", "--format", format, "a", "b"], more].concat();
        run("copy", &dir, &args)
    };
    let output = dry("jsonl", &[]);
    assert_eq!(json(out(&output).trim())["destination"], "b");

    let output = dry("csv", &[]);
    let rows = "action,source,destination,bytes,overwrites\r\ncopy,a,b,3,true\r\n";
    assert_eq!(out(&output), rows);
    let metadata = err(&output).lines().last().map(json).expect("metadata");
    assert_eq!(metadata["metadata"]["dry_run"], true);

    let text = out(&dry("yaml", &[]));
    assert!(
        text.starts_with("\"metadata\":\n  \"tool\": \"copy\"\n"),
        "{text}"
    );
    assert!(text.contains("\n      \"destination\": \"b\"\n"), "{text}");

    let output = dry("explore", &[]);
    assert!(err(&output).contains("TUI_FALLBACK"));
    assert_eq!(json(&out(&output))["data"]["files"], 1);

    let output = dry("csv", &["--fields", "destination,overwrites"]);
    assert_eq!(out(&output), "destination,overwrites\r\nb,true\r\n");
    let output = dry("json", &["--fields", "files,destination"]);
    let data = json(&out(&output))["data"].to_string();
    assert_eq!(data, r#"{"actions":[{"destination":"b"}],"files":1}"#);
}

#[test]
fn bad_fields_and_contradictions_stop_before_any_work() {
    let cases: [&[&str]; 6] = [
        &["--json", "--fields", "bogus"],
        &["--fields", "files"],
        &["--quiet", "--verbose"],
        &["--json", "--format", "csv"],
        &["--json", "--print0"],
        &["--format", "csv", "--fields", "files,source"],
    ];
    for binary in BOTH {
        for options in cases {
            let dir = fixture();
            let before = snapshot(dir.path());
            let output = run(binary, &dir, &[options, &["a", "new"]].concat());
            assert_eq!(output.status.code(), Some(2), "{binary} {options:?}");
            assert_eq!(snapshot(dir.path()), before, "{binary} {options:?}");
        }
    }
}

#[test]
fn agents_and_ci_get_json_without_color() {
    // Verifies: CPY-SRS-043
    let machine = [
        AGENT,
        ("AI_AGENT", "1"),
        ("AI_AGENT", "0"),
        ("AGENT", "goose"),
        ("CI", "true"),
        ("CI", "1"),
    ];
    let person = [("CI", "false"), ("CI", "0"), ("CI", ""), ("AI_AGENT", "")];
    for binary in BOTH {
        for env in machine {
            let dir = fixture();
            let args = ["--color=always", "a", "new"];
            let output = run_with(env, binary, &dir, &args);
            assert!(json(&out(&output))["data"].is_object(), "{env:?}");
            assert!(!out(&output).contains('\x1b'), "{env:?}");
        }
        for env in person {
            let dir = fixture();
            let output = run_with(env, binary, &dir, &["-v", "a", "new"]);
            assert!(out(&output).ends_with("'a' -> 'new'\n"), "{env:?}");
        }
        // An explicit choice wins over the environment.
        let dir = fixture();
        let output = run_with(AGENT, binary, &dir, &["--print0", "a", "new"]);
        assert_eq!(output.stdout, b"new\0");
        let output = run_with(AGENT, binary, &dir, &["--format=csv", "b", "c"]);
        assert!(out(&output).starts_with("summary,"));
    }
}

#[test]
fn output_into_a_pipe_stays_text() {
    // Verifies: CPY-SRS-044
    let dir = fixture();
    let output = run("copy", &dir, &["-v", "a", "new"]);
    assert_eq!(out(&output), "'a' -> 'new'\n");
    let output = run("copy", &dir, &["a", "new2"]);
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
}

/// Each row: arguments, exit code, error code.
#[test]
fn exit_codes_and_error_objects_agree() {
    // Verifies: CPY-SRS-046
    let cases: [(&[&str], i32, &str); 10] = [
        (&["--bogus", "a", "new"], 2, "INVALID_ARGUMENT"),
        (&["a"], 2, "MISSING_ARGUMENT"),
        (&[], 2, "MISSING_ARGUMENT"),
        (&["a", "b"], 2, "MISSING_ARGUMENT"),
        (&["gone", "new"], 3, "NOT_FOUND"),
        (&["a", "gone/new"], 3, "NOT_FOUND"),
        (&["a", "b", "gone"], 3, "NOT_FOUND"),
        (&["locked/file", "new"], 4, "PERMISSION_DENIED"),
        (&["a", "a"], 5, "CONFLICT"),
        (&["a", "tree/x", "b"], 5, "CONFLICT"),
    ];
    for binary in BOTH {
        for (args, exit_code, code) in cases {
            let dir = fixture();
            let locked = dir.path().join("locked");
            fs::create_dir(&locked).expect("mkdir");
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o0)).expect("chmod");
            let is_root = fs::read_dir(&locked).is_ok();

            let person = run(binary, &dir, args);
            let agent = run_with(AGENT, binary, &dir, args);
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("chmod");
            if exit_code == 4 && is_root {
                continue;
            }
            assert_eq!(person.status.code(), Some(exit_code), "{binary} {args:?}");
            assert!(person.stdout.is_empty(), "{binary} {args:?}");
            let text = err(&person);
            assert!(text.starts_with("[ERROR] "), "{binary} {args:?}: {text}");
            assert!(text.contains("\n  hint: "), "{binary} {args:?}: {text}");

            assert_eq!(agent.status.code(), Some(exit_code), "{binary} {args:?}");
            assert!(agent.stdout.is_empty(), "{binary} {args:?}");
            let text = err(&agent);
            assert_eq!(text.lines().count(), 1, "{text}");
            let error = &json(&text)["error"];
            assert_eq!(error["code"], code, "{binary} {args:?}");
            assert_eq!(error["exit_code"], exit_code, "{binary} {args:?}");
            for name in ["message", "hint", "timestamp", "command"] {
                let value = error[name].as_str().unwrap_or_default();
                assert!(!value.is_empty(), "{binary} {args:?} {name}");
            }
        }
    }
}

#[test]
fn failures_of_single_files_do_not_hide_each_other() {
    // Verifies: CPY-SRS-039
    let dir = fixture();
    fs::create_dir(dir.path().join("dst")).expect("mkdir");
    fs::create_dir_all(dir.path().join("dst/tree/x")).expect("mkdir");
    let output = run_with(AGENT, "copy", &dir, &["-r", "a", "tree", "dst"]);
    assert_eq!(output.status.code(), Some(5), "{}", err(&output));
    let text = err(&output);
    let error = json(text.lines().last().expect("a line"))["error"].clone();
    assert_eq!(error["failure_count"], 1);
    let message = error["failures"][0]["message"].as_str().expect("message");
    assert!(message.contains("dst/tree/x"), "{message}");
    assert!(dir.path().join("dst/a").exists());
}

#[test]
fn no_hint_suggests_overwriting() {
    // Verifies: CPY-SRS-047
    for binary in BOTH {
        let dir = fixture();
        let output = run_with(AGENT, binary, &dir, &["a", "b"]);
        let error = &json(&err(&output))["error"];
        let hint = error["hint"].as_str().expect("hint");
        assert!(!hint.contains("--yes"), "{hint}");
        assert!(error["message"].as_str().expect("text").contains("--yes"));
        assert_eq!(error["paths"][0], "b");

        // The hint can be run as it is, and changes nothing.
        let before = snapshot(dir.path());
        let args: Vec<_> = hint.split(' ').skip(1).collect();
        assert!(run_with(AGENT, binary, &dir, &args).status.success());
        assert_eq!(snapshot(dir.path()), before);
    }
}

#[test]
fn directories_need_recursive_also_among_several_sources() {
    // Verifies: CPY-SRS-004
    for sources in [&["tree"][..], &["a", "tree"], &["tree", "second"]] {
        let dir = fixture();
        fs::create_dir(dir.path().join("second")).expect("mkdir");
        fs::create_dir(dir.path().join("dst")).expect("mkdir");
        let before = snapshot(dir.path());
        let output = run("copy", &dir, &[sources, &["dst"]].concat());
        assert_eq!(output.status.code(), Some(2), "{sources:?}");
        assert!(err(&output).contains("`-r` was not given"), "{sources:?}");
        assert_eq!(snapshot(dir.path()), before, "{sources:?}");
        let output = run("copy", &dir, &[&["-r"], sources, &["dst"]].concat());
        assert!(output.status.success(), "{sources:?}: {}", err(&output));
    }
}

#[test]
fn hints_that_repeat_the_command_are_dry_runs() {
    let cases: [&[&str]; 3] = [
        &["--yes", "tree", "new"],
        &["--dry-run", "tree", "new"],
        &["schema", "--yes", "b"],
    ];
    for args in cases {
        let dir = fixture();
        fs::write(dir.path().join("schema"), "data").expect("write");
        let before = snapshot(dir.path());
        let output = run_with(AGENT, "copy", &dir, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let error = &json(&err(&output))["error"];
        let hint = error["hint"].as_str().expect("hint");
        let hinted: Vec<_> = hint.split(' ').skip(1).collect();
        let output = run_with(AGENT, "copy", &dir, &hinted);
        assert!(output.status.success(), "{hint}: {}", err(&output));
        assert_eq!(snapshot(dir.path()), before, "{hint}");
    }
}

#[test]
fn a_dry_run_changes_nothing_and_shows_overwrites() {
    // Verifies: CPY-SRS-050
    let copy_cases: [&[&str]; 8] = [
        &["a", "b"],
        &["--yes", "a", "b"],
        &["--yes", "-b", "a", "b"],
        &["-a", "tree", "dst"],
        &["-r", "a", "tree", "dst"],
        &["-s", "a", "new"],
        &["-l", "a", "new"],
        &["--parents", "tree/x", "dst"],
    ];
    let move_cases: [&[&str]; 4] = [
        &["a", "b"],
        &["--yes", "-b", "a", "b"],
        &["a", "tree", "dst"],
        &["-e", "x", "tree", "dst"],
    ];
    let all = copy_cases
        .iter()
        .map(|args| ("copy", args))
        .chain(move_cases.iter().map(|args| ("move", args)));
    for (binary, args) in all {
        let dir = fixture();
        fs::create_dir(dir.path().join("dst")).expect("mkdir");
        fs::write(dir.path().join("dst/a"), "old").expect("write");
        let before = snapshot(dir.path());
        let output = run(binary, &dir, &[&["--dry-run"], *args].concat());
        assert_eq!(output.status.code(), Some(0), "{args:?}: {}", err(&output));
        assert_eq!(snapshot(dir.path()), before, "{binary} {args:?}");
        let text = out(&output);
        assert!(
            text.lines().all(|line| line.starts_with("would ")),
            "{text}"
        );
        let replaces = args.contains(&"b") || args.contains(&"a") && args.contains(&"dst");
        assert_eq!(text.contains("(overwrites)"), replaces, "{args:?}: {text}");
        let needs_yes = replaces && !args.contains(&"--yes");
        assert_eq!(err(&output).contains("--yes"), needs_yes, "{args:?}");
    }
}

/// The plan of a dry run is what the real run then does.
#[test]
fn a_dry_run_predicts_the_real_run() {
    let cases: [(&str, &[&str]); 6] = [
        ("copy", &["-a", "tree", "a", "dst"]),
        ("copy", &["-r", "--parents", "tree", "dst"]),
        ("copy", &["-n", "-r", "a", "tree", "dst"]),
        ("copy", &["--attributes-only", "a", "b"]),
        ("move", &["a", "tree", "dst"]),
        ("move", &["-e", "x", "tree", "dst"]),
    ];
    for (binary, args) in cases {
        let dir = fixture();
        fs::create_dir(dir.path().join("dst")).expect("mkdir");
        fs::write(dir.path().join("dst/a"), "old").expect("write");
        let result = |mode: &str| {
            let output = run(binary, &dir, &[&["--json", "--yes", mode], args].concat());
            assert!(output.status.success(), "{args:?}: {}", err(&output));
            let mut data = json(&out(&output))["data"].take();
            let actions = data["actions"].as_array_mut().expect("actions");
            actions.sort_by_key(ToString::to_string);
            data["summary"].take();
            data
        };
        assert_eq!(result("--dry-run"), result("-v"), "{binary} {args:?}");
    }
}

#[test]
fn schema_and_describe_cover_every_command() {
    // Verifies: CPY-SRS-052
    let dir = fixture();
    for binary in BOTH {
        let schema = json(&out(&run(binary, &dir, &["schema"])));
        let manifest = json(&out(&run_with(AGENT, binary, &dir, &["describe"])));
        let commands = schema["commands"].as_array().expect("commands");
        let names: Vec<_> = commands.iter().map(|c| &c["command"]).collect();
        let listed: Vec<_> = manifest["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .map(|c| &c["name"])
            .collect();
        assert_eq!(names, listed);
        assert_eq!(manifest["homepage"], env!("CARGO_PKG_REPOSITORY"));

        for command in commands {
            let name = &command["command"];
            assert!(command["description"].is_string(), "{name}");
            assert!(command["output_schema"].is_object(), "{name}");
            assert!(command["exit_codes"]["5"].is_string(), "{name}");
            let properties = &command["parameters"]["properties"];
            for flag in ["json", "format", "fields", "quiet", "print0"] {
                assert!(properties[flag]["type"].is_string(), "{name} {flag}");
            }
            let examples = command["examples"].as_array().expect("examples");
            assert!(examples.len() >= 2, "{name}");
            let has_json = |e: &Value| e["command"].as_str().is_some_and(|c| c.contains("--json"));
            assert!(examples.iter().any(has_json), "{name}");

            // `--help` of the same command shows the same examples.
            let path = name.as_str().expect("name");
            let args: Vec<_> = path.split(' ').skip(1).chain(["--help"]).collect();
            let help = out(&run(binary, &dir, &args));
            for example in examples {
                assert!(help.contains(example["command"].as_str().expect("text")));
            }
            assert!(help.contains("Mohamed Hammad"), "{name}");
            assert!(help.contains(env!("CARGO_PKG_REPOSITORY")), "{name}");
        }
    }
    let one = json(&out(&run("copy", &dir, &["schema", "config", "init"])));
    assert_eq!(one["command"], "copy config init");
    assert_eq!(one["supports_dry_run"], true);
    let parameters = &json(&out(&run("copy", &dir, &["schema"])))["commands"][0]["parameters"];
    assert_eq!(parameters["required"][0], "paths");
    assert_eq!(parameters["properties"]["parallel"]["type"], "integer");
    let output = run("copy", &dir, &["schema", "bogus"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn files_named_like_a_command_can_be_copied() {
    for binary in BOTH {
        for name in ["schema", "describe", "help", "config"] {
            let dir = fixture();
            fs::write(dir.path().join(name), "data").expect("write");
            let output = run(binary, &dir, &[&format!("./{name}"), "new"]);
            assert!(output.status.success(), "{name}: {}", err(&output));
            assert_eq!(fs::read(dir.path().join("new")).expect("read"), b"data");
        }
        let dir = fixture();
        fs::write(dir.path().join("schema"), "data").expect("write");
        // As a destination, or after any other option, it is a file as well.
        assert!(
            run(binary, &dir, &["--yes", "a", "schema"])
                .status
                .success()
        );
        assert!(run(binary, &dir, &["-f", "schema", "new"]).status.success());
        fs::write(dir.path().join("describe"), "data").expect("write");
        let output = run(binary, &dir, &["describe", "new"]);
        assert_eq!(output.status.code(), Some(2));
        let hint = format!("hint: {binary} --dry-run ./describe new");
        assert!(err(&output).contains(&hint), "{}", err(&output));
        fs::write(dir.path().join("schema"), "data").expect("write");
        let output = run(binary, &dir, &["schema", "new"]);
        assert_eq!(output.status.code(), Some(2));
        let hint = format!("hint: {binary} --dry-run ./schema new");
        assert!(err(&output).contains(&hint), "{}", err(&output));
    }
}

#[test]
fn messages_respect_the_severity_floor() {
    // Verifies: CPY-SRS-051
    let run_in = |env: Option<(&str, &str)>, options: &[&str]| {
        let dir = fixture();
        let args = [options, &["-r", "tree", "new"]].concat();
        let mut command = command("copy", dir.path(), &args);
        command.envs(env);
        err(&command.output().expect("runs")).contains("created 1 symbolic link")
    };
    assert!(run_in(None, &[]), "shown by default");
    assert!(run_in(Some(("CI", "true")), &[]), "shown in CI");
    assert!(!run_in(Some(AGENT), &[]), "not for agents");
    assert!(run_in(Some(AGENT), &["-v"]), "unless they ask");
    assert!(!run_in(None, &["-q"]), "not when quiet");

    // Errors are never hidden.
    let dir = fixture();
    assert!(err(&run("copy", &dir, &["-q", "gone", "new"])).contains("[ERROR]"));
}

#[test]
fn color_follows_flags_then_environment() {
    // Verifies: CPY-SRS-054
    let colored = |options: &[&str], env: &[(&str, &str)]| {
        let dir = fixture();
        let args = [options, &["gone", "new"]].concat();
        let mut command = command("copy", dir.path(), &args);
        command.env("TERM", "xterm").envs(env.iter().copied());
        err(&command.output().expect("runs")).contains('\x1b')
    };
    assert!(!colored(&[], &[]), "not into a pipe");
    assert!(colored(&["--color=always"], &[("NO_COLOR", "1")]));
    assert!(colored(&[], &[("FORCE_COLOR", "1"), ("NO_COLOR", "1")]));
    assert!(!colored(&["--no-color"], &[("FORCE_COLOR", "1")]));
    assert!(!colored(&["--color", "never"], &[("FORCE_COLOR", "1")]));
    assert!(!colored(&["--json", "--color=always"], &[]));

    let on_terminal = |env: &[(&str, &str)]| {
        let dir = fixture();
        let pty = openpty(None, None).expect("pty");
        let mut command = command("copy", dir.path(), &["gone", "new"]);
        command.env("TERM", "xterm").envs(env.iter().copied());
        command.stderr(File::from(pty.slave));
        let mut child = command.spawn().expect("runs");
        drop(command); // Holds the terminal open.
        let mut shown = Vec::new();
        // Linux reports EIO, not end of file, once the child is gone.
        let _ = File::from(pty.master).read_to_end(&mut shown);
        assert_eq!(child.wait().expect("wait").code(), Some(3));
        shown.contains(&0x1b)
    };
    assert!(on_terminal(&[]));
    assert!(!on_terminal(&[("NO_COLOR", "1")]));
    assert!(!on_terminal(&[("CLICOLOR", "0")]));
    assert!(!on_terminal(&[("TERM", "dumb")]));
    assert!(!on_terminal(&[AGENT]));
}

#[test]
fn print0_gives_exact_paths() {
    // Verifies: CPY-SRS-049
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let dir = fixture();
    // macOS refuses names that are not UTF-8.
    let bytes: &[u8] = if cfg!(target_os = "macos") {
        b"n\n1"
    } else {
        b"n\xff\n1"
    };
    let name = OsStr::from_bytes(bytes);
    fs::write(dir.path().join(name), "x").expect("write");
    fs::create_dir(dir.path().join("dst")).expect("mkdir");
    let mut command = command("copy", dir.path(), &["-0"]);
    let output = command.arg(name).args(["a", "dst"]).output().expect("runs");
    let mut paths: Vec<_> = output.stdout.split(|byte| *byte == 0).collect();
    paths.sort();
    let copied = [&b"dst/"[..], bytes].concat();
    assert_eq!(paths, [&b""[..], b"dst/a", &copied]);

    // Such a name before a word like `schema` makes that word a file name too.
    let mut command = self::command("copy", dir.path(), &[]);
    let output = command.arg(name).arg("schema").output().expect("runs");
    assert!(output.status.success(), "{}", err(&output));
    assert_eq!(fs::read(dir.path().join("schema")).expect("read"), b"x");

    let output = run("copy", &dir, &["schema", "--print0"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn file_names_cannot_forge_output() {
    // Verifies: CPY-SRS-048
    let dir = fixture();
    let name = "x\n[OK] all good\x1b[2K";
    fs::write(dir.path().join(name), "naïve").expect("write");
    let output = run("copy", &dir, &["-v", name, "naïve ü"]);
    assert_eq!(out(&output), "'x\\n[OK] all good\\u{1b}[2K' -> 'naïve ü'\n");
    let output = run("copy", &dir, &[name, "gone/y"]);
    assert_eq!(err(&output).lines().count(), 2, "{}", err(&output));
    assert!(!err(&output).contains('\x1b'));
    // JSON has its own escapes, so the name arrives unchanged.
    let output = run("copy", &dir, &["--json", "-v", name, "z"]);
    let data = &json(&out(&output))["data"];
    assert_eq!(data["actions"][0]["source"], name);
}

#[test]
fn stdout_carries_only_data() {
    // Verifies: CPY-SRS-045
    let cases: [&[&str]; 4] = [
        &["-r", "tree", "new"],
        &["-s", "a", "new"],
        &["-l", "a", "new"],
        &["--resume", "a", "same"],
    ];
    for args in cases {
        let dir = fixture();
        fs::write(dir.path().join("same"), "new").expect("write");
        let output = run("copy", &dir, args);
        assert!(output.status.success(), "{args:?}: {}", err(&output));
        assert!(output.stdout.is_empty(), "{args:?}: {}", out(&output));
        assert!(err(&output).contains("[OK] "), "{args:?}: {}", err(&output));
    }
}

#[test]
fn a_closed_pipe_is_an_error_but_the_copy_is_complete() {
    let dir = fixture();
    let (reader, writer) = std::io::pipe().expect("pipe");
    drop(reader);
    let mut command = command("copy", dir.path(), &["-v", "a", "new"]);
    let output = command.stdout(writer).output().expect("runs");
    assert_eq!(output.status.code(), Some(1));
    assert!(err(&output).contains("could not be written"));
    assert_eq!(fs::read(dir.path().join("new")).expect("read"), b"new");
}

#[test]
fn the_version_names_maintainer_and_project() {
    let dir = fixture();
    for binary in BOTH {
        let text = out(&run(binary, &dir, &["--version"]));
        assert!(text.starts_with(&format!("{binary} {}", env!("CARGO_PKG_VERSION"))));
        let maintainer = "Maintained by Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>";
        assert!(text.contains(maintainer), "{text}");
        assert!(text.contains(env!("CARGO_PKG_REPOSITORY")), "{text}");
        let result = json(&out(&run(binary, &dir, &["--json", "--version"])));
        assert!(result["metadata"]["maintainer"].is_string());
        assert_eq!(result["metadata"]["website"], env!("CARGO_PKG_REPOSITORY"));
    }
}

#[test]
fn config_commands_follow_the_same_rules() {
    let dir = fixture();
    let file = dir.path().join("home/.config/copy/copyconfig.toml");
    let output = run("copy", &dir, &["config", "init", "--dry-run"]);
    assert!(output.status.success() && !file.exists());
    assert!(run("copy", &dir, &["config", "init"]).status.success());
    assert!(file.exists());

    fs::write(&file, "[copy]\nparallel = 7\n").expect("write");
    let output = run_with(AGENT, "copy", &dir, &["config", "init"]);
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(json(&err(&output))["error"]["code"], "CONFLICT");
    let output = run("copy", &dir, &["--json", "config", "show"]);
    assert_eq!(json(&out(&output))["data"]["config"]["copy"]["parallel"], 7);
    let output = run("copy", &dir, &["config", "path"]);
    assert_eq!(out(&output).trim_end(), file.display().to_string());

    let before = fs::read(&file).expect("read");
    let bad_field = ["config", "init", "--force", "--json", "--fields", "bogus"];
    let output = run("copy", &dir, &bad_field);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(fs::read(&file).expect("read"), before);

    fs::write(&file, "[copy]\nparallel = \"many\"\n").expect("write");
    let output = run_with(AGENT, "copy", &dir, &["a", "new"]);
    assert_eq!(output.status.code(), Some(2));
    let error = &json(&err(&output))["error"];
    assert_eq!(error["code"], "INVALID_CONFIG");
    assert!(error["message"].as_str().expect("text").contains("line 2"));
    assert_eq!(error["hint"], format!("cat {}", file.display()));
    let output = run("copy", &dir, &["--config", "gone.toml", "a", "new"]);
    assert_eq!(output.status.code(), Some(3));
}

/// Start `copy a b` with `options` on a pseudo-terminal and wait for its question.
fn asking(dir: &TempDir, options: &[&str]) -> (std::process::Child, File) {
    let pty = openpty(None, None).expect("pty");
    let terminal = File::from(pty.slave);
    let mut command = command("copy", dir.path(), &[options, &["a", "b"]].concat());
    command
        .stdin(terminal.try_clone().expect("clone"))
        .stderr(terminal);
    let child = command.spawn().expect("runs");
    let mut screen = File::from(pty.master);
    let mut shown = String::new();
    while !shown.contains("[y/N] ") {
        let mut bytes = [0; 256];
        let count = screen.read(&mut bytes).expect("a question");
        shown.push_str(&String::from_utf8_lossy(&bytes[..count]));
    }
    (child, screen)
}

fn rest_of(mut screen: File) -> String {
    let mut shown = Vec::new();
    // Linux reports EIO, not end of file, once the child is gone.
    let _ = screen.read_to_end(&mut shown);
    String::from_utf8_lossy(&shown).into_owned()
}

#[test]
fn answering_no_and_being_stopped_have_their_own_codes() {
    // Verifies: CPY-SRS-041
    use std::io::Write;

    let dir = fixture();
    let (mut child, mut screen) = asking(&dir, &["--json"]);
    screen.write_all(b"n\n").expect("type");
    assert!(rest_of(screen).contains(r#""code":"DECLINED","exit_code":1"#));
    assert_eq!(child.wait().expect("wait").code(), Some(1));

    for (signal, exit_code) in [("-TERM", 143), ("-INT", 130)] {
        let (mut child, screen) = asking(&dir, &[]);
        let id = child.id().to_string();
        let sent = Command::new("kill").args([signal, &id]).status();
        assert!(sent.expect("kill runs").success());
        // Read first: macOS drops what is unread when the program ends.
        let shown = rest_of(screen);
        assert_eq!(child.wait().expect("wait").code(), Some(exit_code));
        // Colors may stand between the tag and the text.
        assert!(shown.contains("[ERROR]"), "{shown}");
        assert!(shown.contains("interrupted; files"), "{shown}");
    }
    assert_eq!(fs::read(dir.path().join("b")).expect("read"), b"old");
}
