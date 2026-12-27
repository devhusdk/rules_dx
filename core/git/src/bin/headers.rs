extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: headers commands <out> <command list> <page>... | headers config <out> <page>... | headers hooks <out> <page>...";

const CATEGORY_BITS: usize = 32;

const COMMAND_STRUCT: &str =
    "struct cmdname_help {\n\tconst char *name;\n\tconst char *help;\n\tuint32_t category;\n};\n";

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn array(name: &str, items: &BTreeSet<String>) -> String {
    let rows = items
        .iter()
        .map(|item| format!("\t{},\n", quoted(item)))
        .collect::<Vec<_>>()
        .concat();
    format!("static const char *{name}[] = {{\n{rows}\tNULL,\n}};\n")
}

fn synopsis<'page>(command: &str, page: &'page str) -> Option<&'page str> {
    page.lines()
        .find_map(|line| line.trim().strip_prefix(command)?.strip_prefix(" - "))
}

fn commands(list: &str, pages: &BTreeMap<String, String>) -> Result<String, String> {
    let rows: Vec<(&str, Vec<&str>)> = list
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            Some((words.next()?, words.collect()))
        })
        .collect();
    let categories: BTreeSet<String> = rows
        .iter()
        .flat_map(|(_, words)| words)
        .map(|word| (*word).to_owned())
        .collect();
    if categories.len() > CATEGORY_BITS {
        return Err(format!(
            "{} command categories do not fit in {CATEGORY_BITS} bits",
            categories.len()
        ));
    }
    let bits = categories
        .iter()
        .enumerate()
        .map(|(bit, category)| format!("#define CAT_{category} (1UL << {bit})\n"))
        .collect::<Vec<_>>()
        .concat();
    let table = rows
        .iter()
        .map(|(command, words)| {
            let help = pages
                .get(*command)
                .and_then(|page| synopsis(command, page))
                .ok_or_else(|| format!("no manual page gives the synopsis of {command}"))?;
            let mask = words
                .iter()
                .map(|word| format!(" | CAT_{word}"))
                .collect::<Vec<_>>()
                .concat();
            Ok(format!(
                "\t{{ {}, N_({}), 0{mask} }},\n",
                quoted(command),
                quoted(help)
            ))
        })
        .collect::<Result<Vec<_>, String>>()?
        .concat();
    let names = array("category_names", &categories);
    Ok(format!(
        "{COMMAND_STRUCT}{bits}{names}static struct cmdname_help command_list[] = {{\n{table}}};\n"
    ))
}

fn config<'page>(pages: impl IntoIterator<Item = &'page String>) -> String {
    let names = pages
        .into_iter()
        .flat_map(|page| page.lines())
        .filter(|line| !line.contains("deprecated"))
        .filter_map(|line| line.strip_suffix("::"))
        .filter(|term| {
            term.trim_start_matches('`')
                .starts_with(|first: char| first.is_ascii_alphabetic())
                && term.contains('.')
        })
        .map(|term| term.replace('`', ""))
        .collect();
    array("config_name_list", &names)
}

fn hooks<'page>(pages: impl IntoIterator<Item = &'page String>) -> String {
    let names = pages
        .into_iter()
        .flat_map(|page| page.lines().zip(page.lines().skip(1)))
        .filter(|(_, rule)| rule.len() >= 4 && rule.bytes().all(|byte| byte == b'~'))
        .map(|(title, _)| title.to_owned())
        .collect();
    array("hook_name_list", &names)
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("read {path}: {error}"))
}

fn read_pages(paths: impl Iterator<Item = String>) -> Result<BTreeMap<String, String>, String> {
    paths
        .map(|path| {
            let name = Path::new(&path)
                .file_stem()
                .ok_or_else(|| format!("{path} names no page"))?
                .to_string_lossy()
                .into_owned();
            Ok((name, read(&path)?))
        })
        .collect()
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let (Some(header), Some(out)) = (args.next(), args.next()) else {
        return Err(USAGE.to_owned());
    };
    let text = match header.as_str() {
        "commands" => {
            let list = read(&args.next().ok_or(USAGE)?)?;
            commands(&list, &read_pages(args)?)?
        }
        "config" => config(read_pages(args)?.values()),
        "hooks" => hooks(read_pages(args)?.values()),
        _ => return Err(USAGE.to_owned()),
    };
    fs::write(&out, text).map_err(|error| format!("write {out}: {error}"))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "headers: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect()
    }

    #[test]
    fn a_command_has_its_synopsis_and_its_category_bits() {
        let list = "# common\n\ngit-add    mainporcelain  worktree\ngit-var    purehelpers\n";
        let pages = pages(&[
            (
                "git-add",
                "git-add(1)\n==========\n\nNAME\n----\ngit-add - Add \"contents\"\n",
            ),
            ("git-var", "NAME\n----\ngit-var - Show a variable\n"),
        ]);
        assert_eq!(
            commands(list, &pages),
            Ok(format!(
                "{COMMAND_STRUCT}\
                 #define CAT_mainporcelain (1UL << 0)\n\
                 #define CAT_purehelpers (1UL << 1)\n\
                 #define CAT_worktree (1UL << 2)\n\
                 static const char *category_names[] = {{\n\
                 \t\"mainporcelain\",\n\t\"purehelpers\",\n\t\"worktree\",\n\tNULL,\n}};\n\
                 static struct cmdname_help command_list[] = {{\n\
                 \t{{ \"git-add\", N_(\"Add \\\"contents\\\"\"), 0 | CAT_mainporcelain | CAT_worktree }},\n\
                 \t{{ \"git-var\", N_(\"Show a variable\"), 0 | CAT_purehelpers }},\n}};\n"
            ))
        );
    }

    #[test]
    fn a_command_without_a_synopsis_is_an_error() {
        let list = "git-add mainporcelain\n";
        for pages in [
            pages(&[]),
            pages(&[("git-add", "NAME\n----\ngit-added - Not it\n")]),
        ] {
            let error = commands(list, &pages).expect_err("no synopsis");
            assert!(error.contains("git-add"), "{error}");
        }
    }

    #[test]
    fn more_categories_than_bits_are_an_error() {
        let words: Vec<String> = (0..=CATEGORY_BITS).map(|bit| format!("c{bit}")).collect();
        let list = format!("git-add {}\n", words.join(" "));
        let pages = pages(&[("git-add", "git-add - Add\n")]);
        let error = commands(&list, &pages).expect_err("too many categories");
        assert!(error.contains("33"), "{error}");
    }

    #[test]
    fn config_names_are_the_dotted_terms_of_every_page() {
        let pages = pages(&[
            (
                "core",
                "`core.bare`::\n\tText about core.bare::\ncore.askPass::\nplain::\n",
            ),
            (
                "add",
                "add.ignore-errors::\nadd.ignoreErrors (deprecated)::\n`.x.y`::\n",
            ),
        ]);
        assert_eq!(
            config(pages.values()),
            "static const char *config_name_list[] = {\n\t\"add.ignore-errors\",\n\t\"core.askPass\",\n\t\"core.bare\",\n\tNULL,\n};\n"
        );
    }

    #[test]
    fn hook_names_are_the_titles_with_a_tilde_rule() {
        let pages = pages(&[(
            "githooks",
            "HOOKS\n-----\n\npre-commit\n~~~~~~~~~~\n\nText\n~~~\n\napplypatch-msg\n~~~~~~~~~~~~~~\n",
        )]);
        assert_eq!(
            hooks(pages.values()),
            "static const char *hook_name_list[] = {\n\t\"applypatch-msg\",\n\t\"pre-commit\",\n\tNULL,\n};\n"
        );
    }
}
