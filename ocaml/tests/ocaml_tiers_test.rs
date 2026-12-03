//! Pins the OCaml warning tiers to the pinned compiler's own warning list.
//!
//! Strict is `+a` minus the documented exclusions, so a compiler upgrade that adds a warning is
//! picked up without edits. Standard names only warnings that point at bugs, and each one is
//! shown to fire on code that has the bug.
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use dx_testing::{Run, command_for, env_file, path_text, read, scratch_dir, write};

type Set = BTreeSet<u32>;

const EXCLUDED: &[(u32, &str)] = &[
    (
        4,
        "fragile-match fights the wildcard arm that open variants and errors need",
    ),
    (
        42,
        "a compatibility warning that fights type-directed disambiguation",
    ),
    (
        70,
        "an interface file for every module, entry points included, which rules cannot always supply",
    ),
];

const TRIGGERS: &[(u32, &str)] = &[
    (5, "let f x y = x + y\nlet () = ignore (f 1)\n"),
    (8, "let f = function Some x -> x\n"),
    (10, "let () = 1; ()\n"),
    (11, "let f = function _ -> 1 | 2 -> 3\n"),
    (14, "let s = \"\\q\"\n"),
    (16, "let f ?(a = 1) = a\n"),
    (21, "let f () = (raise Exit; 1)\n"),
    (23, "type t = { a : int }\nlet f x = { x with a = 1 }\n"),
    (26, "let f () = let x = 1 in 2\n"),
    (
        51,
        "let rec f x = if x = 0 then 0 else 1 + (f [@tailcall]) (x - 1)\n",
    ),
    (53, "let x = (1 [@inline])\n"),
    (
        57,
        "let f = function (Some x, _ | _, Some x) when x > 0 -> x | _ -> 0\n",
    ),
    (71, "let[@tail_mod_cons] f x = x\n"),
    (73, "module F () = struct end\nmodule M = F (struct end)\n"),
];

const STYLE_ONLY: &str = "open List\nlet x = 1\n";

const CLEAN: &str = "let double x = x * 2\n";

fn options(name: &str) -> Vec<String> {
    let json = read(&env_file("TIER_OPTS"));
    let value: serde_json::Value = serde_json::from_str(&json).expect("tier options json");
    value[name]
        .as_array()
        .unwrap_or_else(|| panic!("no {name} options"))
        .iter()
        .map(|item| item.as_str().expect("option text").to_owned())
        .collect()
}

fn ocamlc(args: &[String]) -> Run {
    let stdlib = env_file("STDLIB_CMI");
    let lib = path_text(stdlib.parent().expect("stdlib directory"));
    let mut command = command_for(&env_file("OCAMLC"), &[("OCAMLLIB", &lib)]).expect("command");
    command.args(args);
    dx_testing::run_command(&mut command, std::time::Duration::from_secs(60)).expect("ocamlc runs")
}

fn real_warnings() -> Set {
    let out = ocamlc(&["-warn-help".to_owned()]);
    assert!(out.status.success(), "{}", out.combined());
    out.combined()
        .lines()
        .filter_map(|line| {
            let digits: String = line
                .trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let indented = line.starts_with(' ');
            (indented && !digits.is_empty()).then(|| digits.parse().expect("warning number"))
        })
        .collect()
}

fn enabled(spec: &str, all: &Set) -> Set {
    let mut on = Set::new();
    let mut rest = spec;
    while let Some(sign) = rest.chars().next() {
        assert!(sign == '+' || sign == '-', "unsupported spec {spec}");
        let body: String = rest[1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        rest = &rest[1 + body.len()..];
        let touched: Set = if body == "a" {
            all.clone()
        } else {
            std::iter::once(body.parse().expect("warning number")).collect()
        };
        if sign == '+' {
            on.extend(touched);
        } else {
            on = on.difference(&touched).copied().collect();
        }
    }
    on
}

fn spec(tier: &str) -> String {
    let opts = options(tier);
    assert_eq!(opts.first().map(String::as_str), Some("-w"), "{opts:?}");
    opts[1].clone()
}

static RUNS: AtomicUsize = AtomicUsize::new(0);

fn compile(source: &str, spec_text: &str, errors: bool) -> Run {
    let scratch = scratch_dir(&format!(
        "ocaml_tier_{}",
        RUNS.fetch_add(1, Ordering::Relaxed)
    ));
    let file: PathBuf = scratch.join("fixture.ml");
    write(&file, source);
    let mut args = vec!["-c".to_owned(), "-w".to_owned(), spec_text.to_owned()];
    if errors {
        args.extend(["-warn-error".to_owned(), "+a".to_owned()]);
    }
    args.push(path_text(&file));
    ocamlc(&args)
}

#[test]
fn strict_is_every_warning_of_the_pinned_compiler_minus_the_documented_exclusions() {
    let all = real_warnings();
    assert!(all.len() > 60, "the warning list did not parse: {all:?}");
    let excluded: Set = EXCLUDED.iter().map(|(number, _)| *number).collect();
    assert!(
        excluded.is_subset(&all),
        "excluded warnings the compiler lacks"
    );
    let want: Set = all.difference(&excluded).copied().collect();
    assert_eq!(enabled(&spec("strict"), &all), want);
}

#[test]
fn standard_lists_each_warning_once_and_every_one_is_real_and_triggered() {
    let all = real_warnings();
    let standard = enabled(&spec("standard"), &all);
    let triggers: Set = TRIGGERS.iter().map(|(number, _)| *number).collect();
    assert_eq!(triggers.len(), TRIGGERS.len(), "a trigger is listed twice");
    assert_eq!(standard, triggers, "standard and the trigger table differ");
    assert!(
        standard.is_subset(&all),
        "standard lists warnings the compiler lacks"
    );
    assert!(
        standard.is_subset(&enabled(&spec("strict"), &all)),
        "standard enables a warning that strict leaves off"
    );
}

#[test]
fn each_standard_warning_catches_its_bug_and_stays_quiet_when_off() {
    let standard = spec("standard");
    for (number, source) in TRIGGERS {
        let out = compile(source, &standard, true);
        assert!(
            !out.status.success(),
            "warning {number} did not fail:\n{source}\n{}",
            out.combined()
        );
        assert!(
            out.combined().contains(&format!("warning {number} ")),
            "warning {number} is not the one reported:\n{}",
            out.combined()
        );
        let quiet = compile(source, &format!("{standard}-{number}"), true);
        assert!(quiet.status.success(), "{}", quiet.combined());
    }
}

#[test]
fn strict_rejects_style_that_standard_ignores_and_accepts_clean_code() {
    let standard = compile(STYLE_ONLY, &spec("standard"), true);
    assert!(standard.status.success(), "{}", standard.combined());
    let strict = compile(STYLE_ONLY, &spec("strict"), true);
    assert!(!strict.status.success(), "strict accepted an unused open");
    let clean = compile(CLEAN, &spec("strict"), true);
    assert!(clean.status.success(), "{}", clean.combined());
}
