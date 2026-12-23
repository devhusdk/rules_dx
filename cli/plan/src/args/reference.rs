use core::fmt::Write as _;

use clap::{Arg, Args as _, ValueEnum as _};

use super::command::Command;
use super::grammar::{CommonArgs, subcommand_args, usage_of};
use super::help::{examples, exit_codes, output_line};

const INTRO: &str = "# Command Flags

Use this page to look up the flags of any `dx` command. `dx <command> --help`
prints the same facts in your terminal.
";

#[must_use]
#[inline]
pub fn command_reference() -> String {
    let shared = shared_flags();
    let mut page = INTRO.to_owned();
    page.push_str("\n## Flags For Every Command\n");
    push_flags(&mut page, &shared);
    for command in Command::value_variants() {
        push_command(&mut page, *command, &shared);
    }
    page
}

fn shared_flags() -> Vec<Arg> {
    visible_flags(CommonArgs::augment_args(clap::Command::new("dx")))
}

fn own_flags(command: Command, shared: &[Arg]) -> Vec<Arg> {
    let mut flags = visible_flags(subcommand_args(command));
    flags.retain(|flag| !shared.contains(flag));
    flags
}

fn visible_flags(command: clap::Command) -> Vec<Arg> {
    let mut built = command.disable_help_flag(true);
    built.build();
    built
        .get_arguments()
        .filter(|arg| arg.get_long().is_some() && !arg.is_hide_set())
        .cloned()
        .collect()
}

fn push_command(page: &mut String, command: Command, shared: &[Arg]) {
    let usage: Vec<String> = usage_of(command)
        .lines()
        .map(|line| line.trim_start().to_owned())
        .collect();
    let calls: Vec<String> = examples(command)
        .map(|example| format!("dx {example}"))
        .collect();
    write!(
        page,
        "\n## dx {}\n\n{}\n\n```text\n{}\n```\n\n```sh\n{}\n```\n",
        command.name(),
        escaped(command.describe()),
        usage.join("\n"),
        calls.join("\n"),
    )
    .unwrap_or_default();
    push_flags(page, &own_flags(command, shared));
    let facts = format!(
        "{}\n\n{}\n\n{}",
        command.scopes_text(),
        exit_codes(command),
        output_line(command)
    );
    write!(page, "\n{}\n", escaped(&facts)).unwrap_or_default();
}

fn push_flags(page: &mut String, flags: &[Arg]) {
    if flags.is_empty() {
        return;
    }
    page.push_str("\n| Flag | What it does |\n| --- | --- |\n");
    for flag in flags {
        writeln!(page, "| {} | {} |", flag_cell(flag), help_cell(flag)).unwrap_or_default();
    }
}

fn flag_cell(flag: &Arg) -> String {
    let long = flag.to_string().replace('|', "\\|");
    flag.get_short().map_or_else(
        || format!("`{long}`"),
        |short| format!("`-{short}`, `{long}`"),
    )
}

fn help_cell(flag: &Arg) -> String {
    let mut cell = flag
        .get_help()
        .map_or_else(String::new, |help| escaped(&help.to_string()));
    let values: Vec<String> = flag
        .get_possible_values()
        .iter()
        .filter(|value| !value.is_hide_set())
        .map(|value| format!("`{}`", value.get_name()))
        .collect();
    if !values.is_empty() {
        write!(cell, ". Values: {}", values.join(", ")).unwrap_or_default();
    }
    cell
}

pub(super) fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_code = false;
    for letter in text.chars() {
        if letter == '`' {
            in_code = !in_code;
        } else if !in_code && letter.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::grammar::advertised_flags;
    use super::*;

    #[test]
    fn the_tables_hold_every_advertised_flag_of_every_command() {
        let shared = shared_flags();
        for command in Command::value_variants() {
            let mut listed: Vec<String> = shared
                .iter()
                .chain(&own_flags(*command, &shared))
                .filter_map(|flag| flag.get_long().map(str::to_owned))
                .collect();
            listed.sort();
            assert_eq!(listed, advertised_flags(*command), "dx {}", command.name());
        }
    }

    #[test]
    fn a_flag_cell_shows_the_short_form_and_keeps_a_pipe_inside_the_cell() {
        let flag = Arg::new("compare")
            .long("compare")
            .short('c')
            .value_name("PATH|REF");
        let cells: Vec<String> = visible_flags(clap::Command::new("dx").arg(flag))
            .iter()
            .map(flag_cell)
            .collect();
        assert_eq!(cells, ["`-c`, `--compare <PATH\\|REF>`"]);
    }

    #[test]
    fn a_help_cell_ends_with_the_visible_values() {
        let flag = Arg::new("color")
            .long("color")
            .help("Set color")
            .value_parser([
                clap::builder::PossibleValue::new("auto"),
                clap::builder::PossibleValue::new("never"),
                clap::builder::PossibleValue::new("secret").hide(true),
            ]);
        assert_eq!(help_cell(&flag), "Set color. Values: `auto`, `never`");
    }

    #[test]
    fn markdown_outside_code_is_escaped() {
        assert_eq!(
            escaped("--here <dir> or `dx <a>`"),
            "\\-\\-here \\<dir\\> or `dx <a>`"
        );
    }
}
