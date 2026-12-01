use std::collections::BTreeSet;

use dx_testing::{read_runfiles, runfiles_root};

#[path = "extension_hosts/scan.rs"]
mod scan;
use scan::{Hit, parse_allowlist, scan_patch, scan_starlark, scan_tree};

const ALLOWLIST: &str = "tools/ci/extension_hosts/allowlist.txt";
const FIXTURES: &str = "tools/ci/fixtures/extension_hosts";

fn pairs(hits: &BTreeSet<Hit>) -> BTreeSet<(String, String)> {
    hits.iter()
        .map(|hit| (hit.function.clone(), hit.found.clone()))
        .collect()
}

fn expected(rows: &[(&str, &str)]) -> BTreeSet<(String, String)> {
    rows.iter()
        .map(|(function, found)| ((*function).to_owned(), (*found).to_owned()))
        .collect()
}

fn unlisted(hits: &BTreeSet<Hit>, allowed: &BTreeSet<(String, String)>) -> Vec<String> {
    hits.iter()
        .filter(|hit| !allowed.contains(&(hit.path.clone(), hit.function.clone())))
        .map(Hit::describe)
        .collect()
}

#[test]
fn repo_extensions_only_have_allowlisted_host_reads() {
    let hits = scan_tree(&runfiles_root()).expect("scan the repo sources");
    for hit in &hits {
        println!("{}", hit.describe());
    }
    let allowed = parse_allowlist(&read_runfiles(ALLOWLIST)).expect("allowlist parses");
    let unlisted = unlisted(&hits, &allowed);
    assert!(
        unlisted.is_empty(),
        "module extensions read the host; move it into a repository rule or list it in {ALLOWLIST}:\n{}",
        unlisted.join("\n")
    );
    let used: BTreeSet<(String, String)> = hits
        .iter()
        .map(|hit| (hit.path.clone(), hit.function.clone()))
        .collect();
    let stale: Vec<_> = allowed.difference(&used).collect();
    assert!(stale.is_empty(), "stale entries in {ALLOWLIST}: {stale:?}");
}

#[test]
fn planted_starlark_extension_fails_the_lint() {
    let text = read_runfiles(&format!("{FIXTURES}/planted.bzl.fixture"));
    let hits = scan_starlark("planted.bzl", &text);
    assert_eq!(
        pairs(&hits),
        expected(&[
            ("_helper", "host.os"),
            ("_impl", ".which("),
            ("_impl", ".execute("),
            ("_impl", ".getenv("),
            ("_impl", "module_ctx.os"),
            ("_impl", "os_dependent = True"),
            ("_impl", "arch_dependent = True"),
            ("_other", "alias.os"),
            ("module_extension", "os_dependent = True"),
        ])
    );
    assert_eq!(unlisted(&hits, &BTreeSet::new()).len(), hits.len());
}

#[test]
fn planted_starlark_hits_can_be_listed() {
    let text = read_runfiles(&format!("{FIXTURES}/planted.bzl.fixture"));
    let hits = scan_starlark("planted.bzl", &text);
    let allowed = parse_allowlist("planted.bzl _helper\nplanted.bzl _impl\nplanted.bzl _other\nplanted.bzl module_extension\n")
        .expect("allowlist parses");
    assert!(unlisted(&hits, &allowed).is_empty());
}

#[test]
fn planted_patch_fails_the_lint_on_added_lines_only() {
    let text = read_runfiles(&format!("{FIXTURES}/planted.patch.fixture"));
    let hits = scan_patch("patches/planted.patch", &text);
    assert_eq!(
        pairs(&hits),
        expected(&[("_probe_host", ".getenv("), ("_long", ".which(")])
    );
    let lines: Vec<&str> = text.lines().collect();
    for hit in &hits {
        assert!(lines[hit.line - 1].starts_with('+'), "{}", hit.describe());
    }
}

#[test]
fn allowlist_lines_need_a_path_and_a_function() {
    assert!(parse_allowlist("one\n").is_err());
    assert!(parse_allowlist("a b c\n").is_err());
    assert_eq!(parse_allowlist("\na b\n\n").expect("parses").len(), 1);
}
