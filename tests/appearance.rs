// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Themes and accessible mode of both programs (PRD R-601 to R-604). The order
//! of the sources is tested in `src/appearance/mod.rs`.

use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const BOTH: [&str; 2] = ["copy", "move"];

/// A folder with a file `a`, which is also where the user's settings are read.
fn fixture() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    fs::write(dir.path().join("a"), "new").expect("write");
    dir
}

/// Run a program that works, and return its stdout and stderr.
fn run(binary: &str, dir: &Path, variables: &[(&str, &str)], args: &[&str]) -> (String, String) {
    let mut command = Command::new(match binary {
        "copy" => env!("CARGO_BIN_EXE_copy"),
        _ => env!("CARGO_BIN_EXE_move"),
    });
    for name in [
        "AI_AGENT",
        "AGENT",
        "CI",
        "COLORTERM",
        "FORCE_COLOR",
        "GTK_MODULES",
        "NO_COLOR",
        "SPACECRAFT_A11Y",
        "SPACECRAFT_THEME",
    ] {
        command.env_remove(name);
    }
    let output = command
        .env("HOME", dir)
        .env("XDG_CONFIG_HOME", dir)
        .env("TERM", "xterm")
        .envs(variables.iter().copied())
        .current_dir(dir)
        .args(args)
        .output()
        .expect("binary runs");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let errors = text(&output.stderr);
    assert!(output.status.success(), "{binary} {args:?}: {errors}");
    (text(&output.stdout), errors)
}

fn declare(dir: &Path, declaration: &str) {
    fs::create_dir_all(dir.join("steelbore")).expect("folder");
    fs::write(dir.join("steelbore/theme.toml"), declaration).expect("write");
}

#[test]
fn tags_have_the_color_of_the_theme() {
    // Verifies: CPY-SRS-053
    for binary in BOTH {
        let dir = fixture();
        let args = ["--color=always", "--theme=tokyonight", "-v", "a", "b"];
        let (_, errors) = run(binary, dir.path(), &[("COLORTERM", "truecolor")], &args);
        // The structure color of the theme, #BB9AF7.
        assert!(
            errors.contains("\x1b[38;2;187;154;247m[INFO]\x1b[0m theme `tokyonight`"),
            "{binary}: {errors}"
        );
    }
}

#[test]
fn verbose_names_the_theme_and_what_decided_it() {
    let dir = fixture();
    let variables = [("SPACECRAFT_THEME", "steelbore-blue")];
    let (_, errors) = run(
        "copy",
        dir.path(),
        &variables,
        &["--no-accessible", "-v", "a", "b"],
    );
    assert!(errors.contains("theme `steelbore-blue` (SPACECRAFT_THEME)"));
    assert!(errors.contains("accessible mode off (command line)"));

    declare(dir.path(), "[theme]\nactive = \"steelbore-green\"\n");
    let (_, errors) = run(
        "copy",
        dir.path(),
        &variables,
        &["--no-accessible", "-v", "a", "c"],
    );
    assert!(errors.contains("theme `steelbore-green` (user declaration)"));

    let config = "[theme]\nname = \"tokyonight\"\n[accessibility]\nenabled = true\n";
    fs::write(dir.path().join("copyconfig.toml"), config).expect("write");
    let args = ["--color=always", "-v", "a", "d"];
    let (_, errors) = run("copy", dir.path(), &variables, &args);
    assert!(errors.contains("theme `tokyonight-high-contrast` (configuration, high contrast)"));
    assert!(errors.contains("accessible mode on (configuration)"));
}

#[test]
fn a_broken_declaration_or_unknown_theme_only_warns() {
    // Verifies: CPY-SRS-057
    for broken in [
        "[theme",
        "[theme]\nactive = 3\n",
        "[theme]\ncolor = \"x\"\n",
    ] {
        let dir = fixture();
        declare(dir.path(), broken);
        let args = ["--theme=nope", "-v", "a", "b"];
        let variables = [("SPACECRAFT_THEME", "tokyonight")];
        let (_, errors) = run("copy", dir.path(), &variables, &args);
        assert!(errors.contains("[WARN] ignoring unknown theme `nope`"));
        assert!(errors.contains("theme.toml`: "), "{errors}");
        assert!(errors.contains("theme `tokyonight` (SPACECRAFT_THEME)"));
        assert!(dir.path().join("b").exists());
    }
}

/// `cp -v` prints nothing on stderr, and a pipe shows no theme.
#[test]
fn a_pipe_gets_no_word_about_the_theme() {
    let dir = fixture();
    let variables = [("SPACECRAFT_THEME", "nope")];
    let (output, errors) = run("copy", dir.path(), &variables, &["-v", "a", "b"]);
    assert_eq!((output.as_str(), errors.as_str()), ("'a' -> 'b'\n", ""));
}

#[test]
fn accessible_lines_use_words_instead_of_arrows() {
    // Verifies: CPY-SRS-055
    for (binary, spoken) in [("copy", "copied"), ("move", "renamed")] {
        let dir = fixture();
        let args = ["--accessible", "-v", "a", "b"];
        let (output, errors) = run(binary, dir.path(), &[], &args);
        assert_eq!(output, format!("{spoken} 'a' to 'b'\n"));
        assert!(!errors.contains('\x1b') && !errors.contains('\r'));
    }
}

/// Scripts parse the `-v` lines, so a setting of the user must not change them.
#[test]
fn only_the_option_changes_what_goes_into_a_pipe() {
    let dir = fixture();
    let variables = [("SPACECRAFT_A11Y", "1")];
    let (output, _) = run("copy", dir.path(), &variables, &["-v", "a", "b"]);
    assert_eq!(output, "'a' -> 'b'\n");
    let args = ["--accessible", "--no-accessible", "-v", "a", "c"];
    let (output, _) = run("copy", dir.path(), &variables, &args);
    assert_eq!(output, "'a' -> 'c'\n");
}
