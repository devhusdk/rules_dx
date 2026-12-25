use std::env;
use std::ffi::OsString;

const USAGE_ERROR: i32 = 2;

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
pub fn run<C: Into<i32>>(subcommand: &str, entry: impl FnOnce(&[String]) -> C) -> i32 {
    exit_code(subcommand, env::args_os().skip(1), |args| {
        entry(&text(args))
    })
}

#[inline]
pub fn run_named<C: Into<i32>>(subcommand: &str, entry: impl FnOnce(&[String]) -> C) -> i32 {
    exit_code(subcommand, env::args_os().skip(1), |args| {
        entry(&named(subcommand, args))
    })
}

#[inline]
pub fn run_os<C: Into<i32>>(subcommand: &str, entry: impl FnOnce(&[OsString]) -> C) -> i32 {
    exit_code(subcommand, env::args_os().skip(1), entry)
}

#[cfg(test)]
mod tests {
    use super::{USAGE_ERROR, exit_code, named, text};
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
    fn named_arguments_start_with_the_subcommand() {
        let args = os(&["a"]);
        assert_eq!(text(&args), ["a"]);
        assert_eq!(named("hasher", &args), ["hasher", "a"]);
    }
}
