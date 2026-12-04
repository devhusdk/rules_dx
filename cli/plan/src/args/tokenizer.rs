#[cfg(test)]
mod tests {
    use super::spelled;

    #[test]
    fn a_short_cluster_takes_its_value_word() {
        assert_eq!(spelled("-qo", Some("json")), "-qo=json");
        assert_eq!(spelled("-q", Some("json")), "-q");
    }
}
use std::ffi::{OsStr, OsString};

use clap::Parser as _;

use super::command::Command;
use super::grammar::{Cli, Flags, Verb};
use super::{ArgsError, help};
use clap::error::ErrorKind;
use core::iter;

pub(crate) struct Tokenized {
    pub command: Command,
    pub flags: Flags,
    pub targets: Vec<OsString>,
    pub passthrough: Vec<String>,
}

pub(crate) fn without_usage(text: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in text.lines() {
        if line.starts_with("Usage: ") {
            skipping = true;
            continue;
        }
        if skipping {
            if !line.trim().is_empty() {
                continue;
            }
            skipping = false;
        }
        if line.trim().is_empty() && out.ends_with("\n\n") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_owned()
}

fn map_clap_error<S>(args: &[S], error: &clap::Error) -> ArgsError
where
    S: AsRef<OsStr>,
{
    let kind = error.kind();
    let usage = || ArgsError::Usage {
        text: without_usage(&error.render().to_string()),
    };
    if kind == ErrorKind::DisplayHelp {
        let text = help::help_command_in(args).map_or_else(help::render_top_help, |command| {
            help::render_command_help(command)
        });
        ArgsError::Help { text }
    } else if kind == ErrorKind::DisplayVersion {
        use clap::CommandFactory as _;
        ArgsError::Help {
            text: Cli::command().render_version().clone(),
        }
    } else if kind == ErrorKind::UnknownArgument {
        unsupported_option(args, error).unwrap_or_else(usage)
    } else if kind == ErrorKind::InvalidValue {
        output_value_error(args, error).unwrap_or_else(usage)
    } else {
        usage()
    }
}

fn output_value_error<S>(args: &[S], error: &clap::Error) -> Option<ArgsError>
where
    S: AsRef<OsStr>,
{
    use clap::error::{ContextKind, ContextValue};
    let flag = match error.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(token)) => token.clone(),
        _ => return None,
    };
    let is_output = flag.starts_with("--output") || flag.starts_with("-o");
    let is_color = flag.starts_with("--color");
    let is_fail_on = flag.starts_with("--fail-on");
    if !is_output && !is_color && !is_fail_on {
        return None;
    }
    let value = match error.get(ContextKind::InvalidValue) {
        Some(ContextValue::String(value)) => value.clone(),
        _ => return None,
    };
    if value.is_empty() {
        return None;
    }
    if is_color {
        return Some(ArgsError::BadColor { value });
    }
    if is_fail_on {
        return Some(ArgsError::BadFailOn { value });
    }
    if matches!(value.as_str(), "text" | "json") {
        let command = args
            .iter()
            .filter_map(|word| word.as_ref().to_str())
            .find_map(Command::parse)?;
        return Some(ArgsError::UnsupportedOption {
            command: command.name(),
            option: format!("--output={value}"),
        });
    }
    Some(ArgsError::BadOutput { value })
}

fn reported_flag(token: &str) -> Option<String> {
    if !token.starts_with("--") {
        return None;
    }
    let name = token.split('=').next().unwrap_or(token);
    Some(name.to_owned())
}

fn known_flags() -> Vec<String> {
    use clap::CommandFactory as _;
    let mut names = Vec::new();
    for sub in Cli::command().get_subcommands() {
        for arg in sub.get_arguments() {
            for name in arg.get_long_and_visible_aliases().into_iter().flatten() {
                names.push(format!("--{name}"));
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

fn words_after_command<S>(args: &[S], command_at: usize) -> Vec<String>
where
    S: AsRef<OsStr>,
{
    args.iter()
        .skip(command_at + 1)
        .filter_map(|word| word.as_ref().to_str())
        .take_while(|word| *word != "--")
        .map(canonical_word)
        .collect()
}

fn canonical_word(word: &str) -> String {
    let Some((name, value)) = word.split_once('=') else {
        return reported_flag(word).unwrap_or_else(|| word.to_owned());
    };
    let flag = reported_flag(name).unwrap_or_else(|| name.to_owned());
    format!("{flag}={value}")
}

fn name_of(word: &str) -> &str {
    word.split('=').next().unwrap_or(word)
}

fn spelled(word: &str, next: Option<&str>) -> String {
    if !super::grammar::option_at(word, next).is_some_and(|option| option.used_next) {
        return word.to_owned();
    }
    next.map_or_else(|| word.to_owned(), |value| format!("{word}={value}"))
}

fn unsupported_option<S>(args: &[S], error: &clap::Error) -> Option<ArgsError>
where
    S: AsRef<OsStr>,
{
    use clap::error::{ContextKind, ContextValue};
    let token = match error.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(token)) => token.clone(),
        _ => return None,
    };
    let token_second = reported_flag(&token)?;
    if !known_flags().contains(&token_second) {
        return None;
    }
    let utf8: Vec<(usize, &str)> = args
        .iter()
        .enumerate()
        .filter_map(|(index, word)| word.as_ref().to_str().map(|word| (index, word)))
        .collect();
    let (command_at, command) = utf8
        .iter()
        .enumerate()
        .find_map(|(at, (_, word))| Command::parse(word).map(|command| (at, command)))?;
    let after_command = utf8.iter().any(|(index, word)| {
        *index > command_at && reported_flag(word).as_deref() == Some(token_second.as_str())
    });
    if !after_command {
        return None;
    }
    let words = words_after_command(args, command_at);
    let named = words
        .iter()
        .enumerate()
        .find(|(_, word)| name_of(word) == token_second)
        .map_or_else(
            || token_second.clone(),
            |(index, word)| spelled(word, words.get(index + 1).map(String::as_str)),
        );
    let named_second = if matches!(token_second.as_str(), "--output" | "--report") {
        named
    } else {
        token_second.clone()
    };
    Some(ArgsError::UnsupportedOption {
        command: command.name(),
        option: named_second,
    })
}

fn parse_tokens<S>(args: &[S]) -> Result<Option<Verb>, ArgsError>
where
    S: AsRef<OsStr>,
{
    Cli::try_parse_from(
        iter::once(OsString::from("dx")).chain(args.iter().map(|arg| arg.as_ref().to_os_string())),
    )
    .map(|cli| cli.verb)
    .map_err(|error| map_clap_error(args, &error))
}

pub(crate) fn selected_identity<S>(args: &[S]) -> Option<(Option<OsString>, Vec<String>)>
where
    S: AsRef<OsStr>,
{
    let cli = Cli::try_parse_from(
        iter::once(OsString::from("dx")).chain(args.iter().map(|arg| arg.as_ref().to_os_string())),
    )
    .ok()?;
    let (_, flags, _, _) = cli.verb?.into_parts();
    Some((flags.workspace, flags.bazel_startup_options))
}

pub(crate) fn tokenize<S>(args: &[S]) -> Result<Tokenized, ArgsError>
where
    S: AsRef<OsStr>,
{
    let command = parse_tokens(args)?.ok_or(ArgsError::MissingCommand)?;
    let (command, flags, targets, passthrough) = command.into_parts();
    Ok(Tokenized {
        command,
        flags,
        targets,
        passthrough,
    })
}
