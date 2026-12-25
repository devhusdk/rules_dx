use std::env;
use std::ffi::OsString;

#[macro_export]
macro_rules! main {
    ($run:ident, $name:literal, $entry:path) => {
        const SUBCOMMAND: $crate::Subcommand = $crate::Subcommand::new($name, module_path!());

        fn main() {
            ::std::process::exit($crate::$run(SUBCOMMAND, $entry));
        }
    };
}

const USAGE_ERROR: i32 = 2;

#[derive(Clone, Copy, Debug)]
pub struct Subcommand(&'static str);

impl Subcommand {
    #[must_use]
    pub const fn new(name: &'static str, target: &str) -> Self {
        assert!(
            lists(env!("DX_SUBCOMMANDS"), name, target),
            "list the target and its subcommand in DX_SUBCOMMANDS or SUBCOMMAND_BINARIES in //cli/prebuilt:tools.bzl, which //tools/testing/subcommands tests"
        );
        Self(name)
    }
}

const fn after<'text>(mut text: &'text [u8], mut word: &[u8]) -> Option<&'text [u8]> {
    while let Some((wanted, word_rest)) = word.split_first() {
        match text.split_first() {
            Some((found, text_rest)) if *found == *wanted => {
                text = text_rest;
                word = word_rest;
            }
            _ => return None,
        }
    }
    Some(text)
}

const fn is_pair(text: &[u8], name: &str, target: &str) -> bool {
    if let Some([b'=', rest @ ..]) = after(text, name.as_bytes()) {
        matches!(after(rest, target.as_bytes()), Some([] | [b' ', ..]))
    } else {
        false
    }
}

const fn lists(pairs: &str, name: &str, target: &str) -> bool {
    let mut pairs = pairs.as_bytes();
    let mut starts = true;
    while let Some((byte, rest)) = pairs.split_first() {
        if starts && is_pair(pairs, name, target) {
            return true;
        }
        starts = *byte == b' ';
        pairs = rest;
    }
    false
}

fn text(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn exit_code<C: Into<i32>>(
    subcommand: &str,
    args: impl Iterator<Item = OsString>,
    entry: impl FnOnce(&[OsString]) -> C,
) -> i32 {
    let args: Vec<OsString> = args.collect();
    match args.split_first() {
        Some((first, rest)) if first == subcommand => entry(rest).into(),
        _ => {
            eprintln!("{subcommand}: the first argument must be {subcommand}");
            USAGE_ERROR
        }
    }
}

fn named(subcommand: &str, args: &[OsString]) -> Vec<String> {
    let mut all = vec![subcommand.to_owned()];
    all.extend(text(args));
    all
}

#[inline]
pub fn run<C: Into<i32>>(subcommand: Subcommand, entry: impl FnOnce(&[String]) -> C) -> i32 {
    exit_code(subcommand.0, env::args_os().skip(1), |args| {
        entry(&text(args))
    })
}

#[inline]
pub fn run_named<C: Into<i32>>(subcommand: Subcommand, entry: impl FnOnce(&[String]) -> C) -> i32 {
    exit_code(subcommand.0, env::args_os().skip(1), |args| {
        entry(&named(subcommand.0, args))
    })
}

#[inline]
pub fn run_os<C: Into<i32>>(subcommand: Subcommand, entry: impl FnOnce(&[OsString]) -> C) -> i32 {
    exit_code(subcommand.0, env::args_os().skip(1), entry)
}

#[cfg(test)]
mod tests {
    use super::{USAGE_ERROR, exit_code, lists, named, text};
    use std::ffi::OsString;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_entry_gets_the_arguments_after_its_subcommand() {
        let code = exit_code("hasher", os(&["hasher", "a", "b"]).into_iter(), |args| {
            assert_eq!(args, os(&["a", "b"]));
            7u8
        });
        assert_eq!(code, 7i32);
    }

    #[test]
    fn the_entry_does_not_run_for_another_or_no_subcommand() {
        for args in [&["other", "hasher"][..], &[]] {
            let code = exit_code("hasher", os(args).into_iter(), |_| -> i32 {
                panic!("ran for {args:?}")
            });
            assert_eq!(code, USAGE_ERROR, "{args:?}");
        }
    }

    #[test]
    fn a_subcommand_is_listed_only_with_its_own_target() {
        let pairs = "hasher=hasher release_tool=release_tool_subcommand";
        for (name, target, listed) in [
            ("hasher", "hasher", true),
            ("release_tool", "release_tool_subcommand", true),
            ("hasher", "copied_hasher", false),
            ("hasher", "release_tool_subcommand", false),
            ("release_tool", "release_tool", false),
            ("release", "release_tool_subcommand", false),
            ("tool", "release_tool_subcommand", false),
            ("hasher", "", false),
            ("", "hasher", false),
        ] {
            assert_eq!(lists(pairs, name, target), listed, "{name:?} in {target:?}");
        }
    }

    #[test]
    fn named_arguments_start_with_the_subcommand() {
        let args = os(&["a"]);
        assert_eq!(text(&args), ["a"]);
        assert_eq!(named("hasher", &args), ["hasher", "a"]);
    }
}
