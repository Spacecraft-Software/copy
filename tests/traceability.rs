// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The requirements in `doc/requirements.toml` against the markers in the
//! source: `Implements:` where a requirement is met and `Verifies:` where it is
//! proved. A gap in either direction fails.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    budgets: Budgets,
    need: Vec<Need>,
    requirement: Vec<Requirement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Budgets {
    declared: String,
    machine: String,
    tree: String,
    file: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Need {
    id: String,
    title: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    id: String,
    group: String,
    text: String,
    rationale: String,
    source: String,
    priority: String,
    method: String,
    status: String,
}

/// Where each identifier is cited, by kind of marker.
type Markers = BTreeMap<String, BTreeSet<String>>;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn document() -> Document {
    let text = fs::read_to_string(root().join("doc/requirements.toml")).expect("requirements");
    toml::from_str(&text).expect("valid requirements")
}

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("read_dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The identifiers that follow `marker`, with the file, and for a test its name.
fn markers(marker: &str) -> Markers {
    let mut files = Vec::new();
    for directory in ["src", "tests", "benches", "fuzz/fuzz_targets"] {
        sources(&root().join(directory), &mut files);
    }
    let mut found = Markers::new();
    for file in files {
        let name = file.strip_prefix(root()).expect("prefix").display();
        let mut function = None;
        for line in fs::read_to_string(&file).expect("source").lines() {
            let line = line.trim_start();
            if let Some(rest) = line.strip_prefix("fn ") {
                function = rest.split('(').next().map(str::to_owned);
            }
            let Some(ids) = line
                .strip_prefix("// ")
                .and_then(|line| line.strip_prefix(marker))
            else {
                continue;
            };
            let place = match &function {
                Some(function) => format!("{name}: {function}"),
                None => name.to_string(),
            };
            for id in ids.split(',') {
                let places = found.entry(id.trim().to_owned()).or_default();
                places.insert(place.clone());
            }
        }
    }
    found
}

#[test]
fn every_requirement_has_evidence() {
    // Verifies: CPY-SRS-070
    let document = document();
    let verified = markers("Verifies: ");
    let implemented = markers("Implements: ");
    let known: BTreeSet<&str> = document.requirement.iter().map(|r| r.id.as_str()).collect();

    let mut gaps = Vec::new();
    for (id, places) in verified.iter().chain(&implemented) {
        if !known.contains(id.as_str()) {
            gaps.push(format!("unknown {id} in {places:?}"));
        }
    }
    let mut matrix = String::from("| Requirement | Status | Implemented in | Verified by |\n");
    matrix.push_str("|---|---|---|---|\n");
    for requirement in &document.requirement {
        let Requirement { id, status, .. } = requirement;
        let cell = |markers: &Markers| match markers.get(id) {
            Some(places) => places.iter().cloned().collect::<Vec<_>>().join("<br>"),
            None => String::new(),
        };
        let (code, proof) = (cell(&implemented), cell(&verified));
        writeln!(matrix, "| {id} | {status} | {code} | {proof} |").expect("write");
        if status == "withdrawn" {
            continue;
        }
        if proof.is_empty() {
            gaps.push(format!("{id} has no evidence"));
        }
        // These two are about the whole program and the project.
        let has_no_place = ["Budgets", "Maintenance"].contains(&requirement.group.as_str());
        if code.is_empty() && !has_no_place {
            gaps.push(format!("{id} is not implemented anywhere"));
        }
    }
    let output = Path::new(env!("CARGO_TARGET_TMPDIR")).join("traceability.md");
    fs::write(&output, matrix).expect("write the matrix");
    assert!(gaps.is_empty(), "{gaps:#?}");
}

#[test]
fn requirements_are_well_formed() {
    let document = document();
    let needs: BTreeSet<&str> = document.need.iter().map(|need| need.id.as_str()).collect();
    let used: BTreeSet<&str> = document
        .requirement
        .iter()
        .map(|requirement| requirement.source.as_str())
        .collect();
    assert_eq!(needs, used, "every need has a requirement and the reverse");
    assert_eq!(needs.len(), document.need.len(), "a need is there twice");

    let mut seen = BTreeSet::new();
    for requirement in &document.requirement {
        let Requirement { id, text, .. } = requirement;
        assert!(seen.insert(id), "{id} is there twice");
        let number = id.strip_prefix("CPY-SRS-").expect(id);
        assert!(number.len() == 3 && number.parse::<u16>().is_ok(), "{id}");
        assert_eq!(text.matches(" shall ").count(), 1, "{id}: one obligation");
        assert!(
            text.ends_with('.') && !requirement.rationale.is_empty(),
            "{id}"
        );
        assert!(["mandatory", "expected", "optional"].contains(&requirement.priority.as_str()));
        let methods = ["Test", "Analysis", "Inspection", "Review of design"];
        assert!(methods.contains(&requirement.method.as_str()), "{id}");
        let states = ["draft", "baselined", "implemented", "verified", "withdrawn"];
        assert!(states.contains(&requirement.status.as_str()), "{id}");
        for vague in [
            "must",
            "fast",
            "robust",
            "efficient",
            "secure",
            "etc.",
            "where possible",
        ] {
            assert!(!text.contains(vague), "{id} says `{vague}`");
        }
    }
}

/// `text` for Texinfo, with `...` as code.
fn texinfo(text: &str) -> String {
    let text = text
        .replace('@', "@@")
        .replace('{', "@{")
        .replace('}', "@}");
    let mut result = String::new();
    for (index, part) in text.split('`').enumerate() {
        if index % 2 == 1 {
            write!(result, "@code{{{part}}}").expect("write");
        } else {
            result.push_str(part);
        }
    }
    result
}

fn chapters(document: &Document) -> String {
    // REUSE-IgnoreStart
    let mut out = String::from(
        "@c SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@@SpacecraftSoftware.org>\n\
         @c SPDX-License-Identifier: CC-BY-SA-4.0\n\
         @c Made from requirements.toml by `make requirements`. Do not edit.\n\n\
         @node Needs\n@chapter Needs\n\n@cindex needs\n\
         What the programs are for. Every requirement serves one of these needs.\n\n\
         @table @asis\n",
    )
    // A comment is taken as it is, so the address needs no doubled sign.
    .replace("@@Spacecraft", "@Spacecraft");
    // REUSE-IgnoreEnd
    for need in &document.need {
        let (title, text) = (texinfo(&need.title), texinfo(&need.text));
        write!(out, "@item {}: {title}\n{text}\n\n", need.id).expect("write");
    }
    out.push_str(
        "@end table\n\n@node Requirements\n@chapter Requirements\n\n@cindex requirements\n\
         What the programs do. @emph{Shall} marks an obligation. Each requirement names the\n\
         need it serves, and the source code names its evidence. The status\n\
         @emph{verified} means that this evidence exists and passes.\n\n",
    );
    let mut group = "";
    for requirement in &document.requirement {
        if requirement.group != group {
            if !group.is_empty() {
                out.push_str("@end table\n\n");
            }
            group = &requirement.group;
            write!(out, "@unnumberedsec {group}\n\n").expect("write");
            if group == "Budgets" {
                let Budgets {
                    declared,
                    machine,
                    tree,
                    file,
                } = &document.budgets;
                write!(
                    out,
                    "Declared on {declared}, before the first measurement.\n\n\
                     @table @asis\n@item Reference machine\n{}.\n@item Reference tree\n{}.\n\
                     @item Reference file\n{}.\n@end table\n\n",
                    texinfo(machine),
                    texinfo(tree),
                    texinfo(file)
                )
                .expect("write");
            }
            out.push_str("@table @asis\n");
        }
        write!(
            out,
            "@item {}\n{}\n\n@emph{{Why:}} {}\n@*{}, {}, {}, {}.\n\n",
            requirement.id,
            texinfo(&requirement.text),
            texinfo(&requirement.rationale),
            requirement.source,
            requirement.priority,
            requirement.method.to_lowercase(),
            requirement.status,
        )
        .expect("write");
    }
    out.push_str("@end table\n");
    out
}

#[test]
fn the_manual_holds_the_current_requirements() {
    let path = root().join("doc/requirements.texi");
    let expected = chapters(&document());
    if std::env::var_os("UPDATE_REQUIREMENTS").is_some() {
        fs::write(&path, expected).expect("write");
        return;
    }
    let found = fs::read_to_string(&path).unwrap_or_default();
    assert!(found == expected, "run `make requirements`");
}

#[test]
fn every_dependency_has_a_record() {
    // Verifies: CPY-SRS-068
    let read = |name: &str| fs::read_to_string(root().join(name)).expect(name);
    let manifest: toml::Table = toml::from_str(&read("Cargo.toml")).expect("manifest");
    let mut wanted = BTreeSet::new();
    for table in ["dependencies", "dev-dependencies"] {
        wanted.extend(manifest[table].as_table().expect(table).keys().cloned());
    }
    let records = read("DEPENDENCIES.md");
    let mut found = BTreeSet::new();
    for record in records.split("\n## ").skip(1) {
        let (name, body) = record.split_once('\n').expect("a body");
        let Some(name) = name.strip_prefix('`').and_then(|n| n.strip_suffix('`')) else {
            continue; // A section about something else.
        };
        found.insert(name.to_owned());
        for field in [
            "Purpose",
            "Provenance",
            "Maintenance",
            "Security history",
            "Unsafe code",
            "Weight",
            "Alternatives",
            "Exit plan",
        ] {
            let start = format!("- **{field}:** ");
            assert!(
                body.lines()
                    .any(|l| l.starts_with(&start) && l.len() > start.len()),
                "{name} has no {field}"
            );
        }
    }
    assert_eq!(
        found, wanted,
        "records on the left, Cargo.toml on the right"
    );
}
