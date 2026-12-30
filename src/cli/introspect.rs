// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! `schema` and `describe`: the programs explain themselves to a program.
//!
//! Commands and parameters come from the argument parser, so they cannot
//! disagree with what is accepted. Only what the parser does not know, such as
//! examples and the shape of the output, is written here.

// Implements: CPY-SRS-052

use crate::cli::output::Format;
use crate::cli::run::Program;
use crate::error::CliError;
use crate::problem::{ERROR_CODES, EXIT_CODES, MESSAGE_CODES, Problem};
use crate::report::{Action, Reporter};
use clap::builder::ValueRange;
use clap::{Arg, ArgAction, Command, Subcommand, ValueEnum};
use serde_json::{Map, Value, json};
use std::any::TypeId;

pub const HOMEPAGE: &str = env!("CARGO_PKG_REPOSITORY");
pub const MAINTAINER: &str = "Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>";

/// Text of `--version`, after the program name.
pub const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    "\nMaintained by Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>\n",
    env!("CARGO_PKG_REPOSITORY"),
    "\nLicense: ",
    env!("CARGO_PKG_LICENSE")
);

const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

#[derive(Debug, Subcommand)]
pub enum MoveCommands {
    /// Print a JSON Schema of the commands, options and output
    #[command(after_help = help_footer("move schema"))]
    Schema {
        /// Only this command, such as `describe`
        command: Vec<String>,
    },
    /// Print a short summary of what the program can do
    #[command(after_help = help_footer("move describe"))]
    Describe,
}

/// What the parser does not know about a command.
struct Facts {
    path: &'static str,
    /// Description and command line.
    examples: &'static [(&'static str, &'static str)],
    is_idempotent: bool,
    is_destructive: bool,
    output: fn() -> Value,
}

const FACTS: [Facts; 9] = [
    Facts {
        path: "copy",
        examples: &[
            ("Copy a file", "copy notes.txt backup.txt"),
            (
                "Copy a directory and keep all attributes",
                "copy -a photos/ /mnt/backup/",
            ),
            (
                "See what would be overwritten",
                "copy --dry-run -r site/ /srv/www/",
            ),
            (
                "Copy and get the result as JSON",
                "copy --json -r src/ dst/",
            ),
        ],
        is_idempotent: false,
        is_destructive: true,
        output: copy_output,
    },
    Facts {
        path: "copy config init",
        examples: &[
            ("Write a file with the defaults", "copy config init"),
            ("The same, with the path as JSON", "copy config init --json"),
        ],
        is_idempotent: false,
        is_destructive: true,
        output: || {
            object(json!({
                "path": { "type": "string" },
                "created": { "type": "boolean", "description": "false in a dry run" },
            }))
        },
    },
    Facts {
        path: "copy config show",
        examples: &[
            ("Print the settings in use", "copy config show"),
            ("The same as JSON", "copy config show --json"),
        ],
        is_idempotent: true,
        is_destructive: false,
        output: || {
            object(json!({
                "files": { "type": "array", "items": { "type": "string" } },
                "config": { "type": "object" },
            }))
        },
    },
    Facts {
        path: "copy config path",
        examples: &[
            ("Print the configuration file in use", "copy config path"),
            ("The same as JSON", "copy config path --json"),
        ],
        is_idempotent: true,
        is_destructive: false,
        output: || {
            object(json!({
                "path": { "type": ["string", "null"], "description": "null when no file exists" },
            }))
        },
    },
    Facts {
        path: "copy schema",
        examples: &[
            ("Describe every command", "copy schema --json"),
            ("Describe one command", "copy schema config init"),
        ],
        is_idempotent: true,
        is_destructive: false,
        output: || json!({ "type": "object" }),
    },
    Facts {
        path: "copy describe",
        examples: &[
            ("Summarize the program", "copy describe"),
            (
                "Only the list of commands",
                "copy describe --json --fields commands",
            ),
        ],
        is_idempotent: true,
        is_destructive: false,
        output: || json!({ "type": "object" }),
    },
    Facts {
        path: "move",
        examples: &[
            ("Rename a file", "move draft.txt final.txt"),
            ("Move files into a directory", "move a.txt b.txt archive/"),
            (
                "See what would be overwritten",
                "move --dry-run a.txt b.txt archive/",
            ),
            (
                "Move and get the result as JSON",
                "move --json a.txt archive/",
            ),
        ],
        is_idempotent: false,
        is_destructive: true,
        output: move_output,
    },
    Facts {
        path: "move schema",
        examples: &[
            ("Describe every command", "move schema --json"),
            ("Describe one command", "move schema describe"),
        ],
        is_idempotent: true,
        is_destructive: false,
        output: || json!({ "type": "object" }),
    },
    Facts {
        path: "move describe",
        examples: &[
            ("Summarize the program", "move describe"),
            (
                "Only the list of commands",
                "move describe --json --fields commands",
            ),
        ],
        is_idempotent: true,
        is_destructive: false,
        output: || json!({ "type": "object" }),
    },
];

/// Examples and contact, for the end of `--help`. A path that only groups
/// commands, such as `copy config`, shows the examples of its members.
pub fn help_footer(path: &str) -> String {
    let is_group = !FACTS.iter().any(|facts| facts.path == path);
    let mut text = String::from("Examples:\n");
    for facts in &FACTS {
        if facts.path == path || is_group && facts.path.starts_with(path) {
            for (description, command) in facts.examples {
                text.push_str(&format!("  # {description}\n  {command}\n"));
            }
        }
    }
    text.push_str(&format!("\nProject: {HOMEPAGE}\nMaintainer: {MAINTAINER}"));
    text
}

/// An object schema in which every property is always present.
fn object(properties: Value) -> Value {
    let names: Vec<_> = properties
        .as_object()
        .into_iter()
        .flat_map(Map::keys)
        .cloned()
        .collect();
    json!({ "type": "object", "required": names, "properties": properties })
}

fn actions() -> Value {
    json!({
        "type": "array",
        "description": "present with --verbose, --dry-run, or --fields naming one of its fields",
        "items": object(json!({
            "action": { "type": "string", "enum": Action::NAMES },
            "source": { "type": ["string", "null"] },
            "destination": { "type": "string" },
            "bytes": { "type": ["integer", "null"] },
            "overwrites": { "type": "boolean" },
        })),
    })
}

fn with_actions(totals: Value) -> Value {
    let mut schema = object(totals);
    schema["properties"]["actions"] = actions();
    schema
}

fn count(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

fn copy_output() -> Value {
    with_actions(json!({
        "summary": { "type": "string" },
        "files": count("files and pipes copied"),
        "directories": count("directories created"),
        "links": count("symbolic and hard links made"),
        "bytes_total": count("size of the copied files"),
        "overwritten": count("existing files replaced"),
        "skipped": count("files left alone because of -n, -u or --resume"),
    }))
}

fn move_output() -> Value {
    with_actions(json!({
        "summary": { "type": "string" },
        "moved": count("files and directories moved"),
        "overwritten": count("existing files replaced"),
        "skipped": count("files left alone because of -n or -u"),
    }))
}

/// Every command that can be run, with its full name.
fn commands<P: Program>() -> Vec<(String, Command)> {
    fn collect(name: String, command: &Command, found: &mut Vec<(String, Command)>) {
        let is_group = command.is_subcommand_required_set();
        if !is_group {
            found.push((name.clone(), command.clone()));
        }
        for child in command.get_subcommands() {
            collect(format!("{name} {}", child.get_name()), child, found);
        }
    }
    let mut root = P::command();
    root.build(); // Hands the global options down to the subcommands.
    let mut found = Vec::new();
    collect(P::TOOL.to_string(), &root, &mut found);
    found
}

fn describe_command(name: &str, command: &Command) -> Value {
    let facts = FACTS.iter().find(|facts| facts.path == name);
    let supports_dry_run = command
        .get_arguments()
        .any(|arg| arg.get_id().as_str() == "dry_run");
    json!({
        "description": command.get_about().map(ToString::to_string),
        "supports_json": true,
        "supports_dry_run": supports_dry_run,
        "idempotent": facts.is_some_and(|facts| facts.is_idempotent),
        "destructive": facts.is_some_and(|facts| facts.is_destructive),
    })
}

/// How an option is written on the command line.
fn spelling(arg: &Arg) -> String {
    let takes_value = arg.get_action().takes_values();
    let value = arg
        .get_value_names()
        .and_then(|names| names.first())
        .map_or("VALUE", |name| name.as_str());
    let mut forms = Vec::new();
    forms.extend(arg.get_short().map(|short| format!("-{short}")));
    let aliases = arg.get_visible_aliases().unwrap_or_default();
    forms.extend(
        arg.get_long()
            .into_iter()
            .chain(aliases)
            .map(|long| format!("--{long}")),
    );
    if forms.is_empty() {
        return "positional".to_string();
    }
    let forms = forms.join(", ");
    match arg.get_num_args() {
        _ if !takes_value => forms,
        Some(range) if range.min_values() == 0 => format!("{forms}[={value}]"),
        _ => format!("{forms} {value}"),
    }
}

fn parameter(arg: &Arg) -> Value {
    let mut schema = Map::new();
    let choices: Vec<_> = arg
        .get_possible_values()
        .iter()
        .map(|choice| choice.get_name().to_string())
        .collect();
    let is_number = arg.get_value_parser().type_id() == TypeId::of::<usize>();
    let is_list = matches!(arg.get_action(), ArgAction::Append)
        || arg
            .get_num_args()
            .is_some_and(|range: ValueRange| range.max_values() > 1)
        || arg.get_value_delimiter().is_some();
    if !arg.get_action().takes_values() {
        schema.insert("type".into(), "boolean".into());
        schema.insert("default".into(), false.into());
    } else if is_list {
        schema.insert("type".into(), "array".into());
        schema.insert("items".into(), json!({ "type": "string" }));
    } else if is_number {
        schema.insert("type".into(), "integer".into());
        schema.insert("minimum".into(), 0.into());
        let default = arg.get_default_values().first();
        if let Some(default) = default.and_then(|value| value.to_str()?.parse::<u64>().ok()) {
            schema.insert("default".into(), default.into());
        }
    } else {
        schema.insert("type".into(), "string".into());
        if !choices.is_empty() {
            schema.insert("enum".into(), choices.into());
        }
    }
    let help = arg.get_help().map(ToString::to_string).unwrap_or_default();
    let description = format!("{help} [{}]", spelling(arg));
    schema.insert("description".into(), description.into());
    schema.into()
}

fn command_schema(name: &str, command: &Command) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for arg in command.get_arguments() {
        if matches!(arg.get_id().as_str(), "help" | "version") {
            continue;
        }
        let name = arg
            .get_long()
            .map_or(arg.get_id().as_str(), |long| long)
            .replace('-', "_");
        if arg.is_required_set() {
            required.push(name.clone());
        }
        properties.insert(name, parameter(arg));
    }
    let facts = FACTS.iter().find(|facts| facts.path == name);
    let examples: Vec<_> = facts
        .into_iter()
        .flat_map(|facts| facts.examples)
        .map(|(description, command)| json!({ "command": command, "description": description }))
        .collect();
    let mut schema = json!({ "$schema": DIALECT, "command": name });
    if let (Some(schema), Value::Object(summary)) =
        (schema.as_object_mut(), describe_command(name, command))
    {
        schema.extend(summary);
    }
    schema["parameters"] = json!({
        "type": "object",
        "required": required,
        "properties": properties,
    });
    schema["output_schema"] = facts.map_or(Value::Null, |facts| (facts.output)());
    schema["exit_codes"] = EXIT_CODES
        .iter()
        .map(|(code, meaning)| ((*code).to_string(), Value::from(*meaning)))
        .collect::<Map<_, _>>()
        .into();
    schema["examples"] = examples.into();
    schema
}

/// `schema [COMMAND]`
///
/// # Errors
/// The problem to report: an unknown command, or a failure to print.
pub fn schema<P: Program>(wanted: &[String], reporter: &Reporter) -> Result<(), Problem> {
    // `copy schema copy` names the program itself.
    let wanted = match wanted.split_first() {
        Some((first, rest)) if first == P::TOOL => rest,
        _ => wanted,
    };
    let is_root = wanted.is_empty();
    let path = [&[P::TOOL.to_string()], wanted].concat().join(" ");
    let mut schemas: Vec<_> = commands::<P>()
        .iter()
        .filter(|(name, _)| *name == path || name.starts_with(&format!("{path} ")))
        .map(|(name, command)| command_schema(name, command))
        .collect();
    let document = match schemas.len() {
        0 => {
            let error = CliError::Validation(format!("unknown command `{path}`"));
            return Err(Problem::from_cli(&error, reporter.invocation()));
        }
        1 => schemas.remove(0),
        _ if is_root => json!({
            "$schema": DIALECT,
            "tool": P::TOOL,
            "version": env!("CARGO_PKG_VERSION"),
            "commands": schemas,
            "error_codes": ERROR_CODES
                .iter()
                .map(|(code, exit_code, meaning)| {
                    json!({ "code": code, "exit_code": exit_code, "description": meaning })
                })
                .collect::<Vec<_>>(),
            "message_codes": MESSAGE_CODES
                .iter()
                .map(|(code, meaning)| json!({ "code": code, "description": meaning }))
                .collect::<Vec<_>>(),
        }),
        _ => json!({ "$schema": DIALECT, "commands": schemas }),
    };
    reporter.bare_document(document)
}

/// `describe`
///
/// # Errors
/// The problem to report when the result cannot be printed.
pub fn describe<P: Program>(reporter: &Reporter) -> Result<(), Problem> {
    let commands = commands::<P>();
    let summaries: Vec<_> = commands
        .iter()
        .map(|(name, command)| {
            let mut summary = Map::from_iter([("name".to_string(), Value::from(name.as_str()))]);
            if let Value::Object(facts) = describe_command(name, command) {
                summary.extend(facts);
            }
            summary
        })
        .collect();
    let global_flags: Vec<_> = P::command()
        .get_arguments()
        .filter(|arg| arg.is_global_set())
        .filter_map(|arg| arg.get_long().map(|long| format!("--{long}")))
        .chain(["--dry-run", "--yes", "--help", "--version"].map(String::from))
        .collect();
    let formats: Vec<_> = Format::value_variants()
        .iter()
        .filter_map(|format| format.to_possible_value())
        .map(|format| format.get_name().to_string())
        .collect();
    reporter.bare_document(json!({
        "tool": P::TOOL,
        "version": env!("CARGO_PKG_VERSION"),
        "description": P::command().get_about().map(ToString::to_string),
        "license": env!("CARGO_PKG_LICENSE"),
        "homepage": HOMEPAGE,
        "maintainer": MAINTAINER,
        "commands": summaries,
        "global_flags": global_flags,
        "output_formats": formats,
        "mcp_available": false,
        "schema_command": format!("{} schema", P::TOOL),
        "context_files": ["AGENTS.md", "SKILL.md", "CONTRIBUTING.md"],
    }))
}
