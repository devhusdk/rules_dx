#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Pins the Haskell tiers to the pinned GHC's and hlint's own rule lists.
//!
//! Strict GHC is `-Weverything` minus the documented exclusions and strict hlint enables every
//! group the pinned binary embeds minus the documented exclusions, so a toolchain upgrade that
//! adds a warning or a group is picked up without edits and a renamed one fails here.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use dx_testing::{env_file, resolve_runfiles};

type Set = BTreeSet<String>;

const EXCLUDED_WARNINGS: &[(&str, &str)] = &[
    (
        "implicit-prelude",
        "fires on every module that has not switched the Prelude off",
    ),
    (
        "missing-safe-haskell-mode",
        "fires on every module until it carries a Safe Haskell pragma",
    ),
    (
        "unsafe",
        "fires on a module with no imports, so no source can satisfy it",
    ),
    (
        "safe",
        "is the opposite of unsafe: a module is inferred one or the other",
    ),
    (
        "trustworthy-safe",
        "fires on a module that is inferred safe, the opposite of unsafe",
    ),
    (
        "inferred-safe-imports",
        "needs -fpackage-trust, which no build here sets",
    ),
    (
        "missed-specialisations",
        "reports imported functions that lack INLINABLE, which the caller cannot fix",
    ),
    (
        "all-missed-specialisations",
        "reports the same, for functions the module itself exports as well",
    ),
    (
        "missing-kind-signatures",
        "asks for a standalone kind signature on every type, ceremony that -Wmissing-poly-kind-signatures covers where it matters",
    ),
    (
        "missing-role-annotations",
        "asks for a role annotation on every type, ceremony",
    ),
    (
        "prepositive-qualified-module",
        "rejects the import Mod qualified as M position, a house style",
    ),
    (
        "missing-local-signatures",
        "asks for a signature on every local binding, which fights the idiom",
    ),
    (
        "monomorphism-restriction",
        "fires wherever the monomorphism restriction applies, so the rule is incorrect for code that relies on it",
    ),
];

const EXCLUDED_EXECUTABLE_WARNING: &str = "missing-export-lists";

const EXCLUDED_GROUPS: &[(&str, &str)] = &[
    ("codeworld", "rules for the CodeWorld teaching library only"),
    (
        "testing",
        "is hlint's own marker for its test suite, not a rule set",
    ),
    (
        "monomorphic",
        "rewrites only valid for monomorphic functions, so it flags code that the rewrite breaks",
    ),
    (
        "partial-strict",
        "flags every use of a partial function such as succ, with no safe replacement",
    ),
    ("dollar", "prefers $ over parentheses, a house style"),
    (
        "use-lens",
        "suggests lens combinators for code that does not use lens",
    ),
    (
        "generalise-for-conciseness",
        "trades type precision for brevity",
    ),
];

const BUG_BUILTIN_HINTS: &[&str] = &[
    "Parse error",
    "Avoid restricted function",
    "Avoid restricted module",
    "Missing NOINLINE pragma",
];

const CLEAN: &str = "module Clean (greet) where\n\nimport Data.List (intercalate)\n\n-- | Greets everyone.\ngreet :: [String] -> String\ngreet = intercalate \", \"\n";

const CLEAN_DATA: &str = "module Shape (Shape (Circle, Square), describe) where\n\nimport qualified Data.List as List\n\n-- | A shape.\ndata Shape = Circle Int | Square Int\n\n-- | Names the shapes.\ndescribe :: [Shape] -> String\ndescribe shapes = List.intercalate \",\" (fmap name shapes)\n  where\n    name (Circle _) = \"circle\"\n    name (Square _) = \"square\"\n";

const STYLE_DIRTY: &str =
    "module Style (greet) where\n\nimport Data.List\n\ngreet name = \"hello \" ++ name\n";

const BUG_HLINT: &str = "module Bug (counter, firstOf, tupleLen) where\n\nimport Data.IORef (IORef, newIORef)\nimport System.IO.Unsafe (unsafePerformIO)\n\ncounter :: IORef Int\ncounter = unsafePerformIO (newIORef 0)\n\nfirstOf :: [Int] -> Int\nfirstOf = head\n\ntupleLen :: Int\ntupleLen = length (1 :: Int, 2 :: Int)\n";

const STYLE_HLINT: &str = "module Style (greet, check) where\n\ngreet :: String -> String\ngreet name = \"hello \" ++ name\n\ncheck :: Bool -> IO ()\ncheck ok = if ok then pure () else fail \"no\"\n";

struct Trigger {
    flag: &'static str,
    args: &'static [&'static str],
    files: &'static [(&'static str, &'static str)],
}

const STRICT_ONLY_TRIGGERS: &[Trigger] = &[
    Trigger {
        flag: "-Wdodgy-exports",
        args: &[],
        files: &[("T.hs", "module T (S (..)) where\n\ntype S = Int\n")],
    },
    Trigger {
        flag: "-Wdodgy-imports",
        args: &[],
        files: &[(
            "T.hs",
            "module T (x) where\n\nimport Data.Maybe hiding (nothingSuchHere)\n\nx :: Int\nx = 1\n",
        )],
    },
    Trigger {
        flag: "-Wduplicate-exports",
        args: &[],
        files: &[("T.hs", "module T (x, x) where\n\nx :: Int\nx = 1\n")],
    },
    Trigger {
        flag: "-Wsimplifiable-class-constraints",
        args: &[],
        files: &[(
            "T.hs",
            "module T (f) where\n\nf :: Eq [a] => a -> a\nf = id\n",
        )],
    },
    Trigger {
        flag: "-Wwarnings-deprecations",
        args: &[],
        files: &[
            (
                "Old.hs",
                "module Old (old) where\n\n{-# DEPRECATED old \"use new\" #-}\nold :: Int\nold = 1\n",
            ),
            (
                "T.hs",
                "module T (x) where\n\nimport Old (old)\n\nx :: Int\nx = old\n",
            ),
        ],
    },
];

const TRIGGERS: &[Trigger] = &[
    Trigger {
        flag: "-Wincomplete-patterns",
        args: &[],
        files: &[(
            "T.hs",
            "module T (f) where\n\nf :: Maybe Int -> Int\nf (Just x) = x\n",
        )],
    },
    Trigger {
        flag: "-Wincomplete-uni-patterns",
        args: &[],
        files: &[(
            "T.hs",
            "module T (f) where\n\nf :: Maybe Int -> Int\nf = \\(Just x) -> x\n",
        )],
    },
    Trigger {
        flag: "-Wincomplete-record-updates",
        args: &[],
        files: &[(
            "T.hs",
            "module T (T (..), u) where\n\ndata T = A {a :: Int} | B\n\nu :: T -> T\nu t = t {a = 1}\n",
        )],
    },
    Trigger {
        flag: "-Woverlapping-patterns",
        args: &[],
        files: &[(
            "T.hs",
            "module T (f) where\n\nf :: Int -> Int\nf _ = 1\nf 0 = 2\n",
        )],
    },
    Trigger {
        flag: "-Wmissing-fields",
        args: &[],
        files: &[(
            "T.hs",
            "module T (R (..), r) where\n\ndata R = R {a :: Int}\n\nr :: R\nr = R {}\n",
        )],
    },
    Trigger {
        flag: "-Wmissing-methods",
        args: &[],
        files: &[(
            "T.hs",
            "module T (C (..)) where\n\nclass C a where\n  m :: a -> Int\n\ninstance C Int\n",
        )],
    },
    Trigger {
        flag: "-Woverflowed-literals",
        args: &[],
        files: &[(
            "T.hs",
            "module T (x) where\n\nimport Data.Int (Int8)\n\nx :: Int8\nx = 300\n",
        )],
    },
    Trigger {
        flag: "-Wempty-enumerations",
        args: &[],
        files: &[("T.hs", "module T (x) where\n\nx :: [Int]\nx = [5 .. 1]\n")],
    },
    Trigger {
        flag: "-Wunused-do-bind",
        args: &[],
        files: &[(
            "T.hs",
            "module T (f) where\n\nf :: IO ()\nf = do\n  pure (1 :: Int)\n  pure ()\n",
        )],
    },
    Trigger {
        flag: "-Wwrong-do-bind",
        args: &[],
        files: &[(
            "T.hs",
            "module T (g) where\n\nf :: Maybe (Maybe Int)\nf = Nothing\n\ng :: Maybe ()\ng = do\n  f\n  Just ()\n",
        )],
    },
    Trigger {
        flag: "-Winaccessible-code",
        args: &[],
        files: &[(
            "T.hs",
            "{-# LANGUAGE GADTs #-}\nmodule T (f) where\n\ndata G a where\n  GI :: G Int\n\nf :: G Bool -> Int\nf GI = 1\n",
        )],
    },
    Trigger {
        flag: "-Wtyped-holes",
        args: &["-fdefer-typed-holes"],
        files: &[("T.hs", "module T (x) where\n\nx :: Int\nx = _\n")],
    },
    Trigger {
        flag: "-Wnoncanonical-monad-instances",
        args: &[],
        files: &[(
            "T.hs",
            "module T (W (..)) where\n\nnewtype W a = W a\n\ninstance Functor W where\n  fmap f (W a) = W (f a)\n\ninstance Applicative W where\n  pure = W\n  W f <*> W a = W (f a)\n\ninstance Monad W where\n  W a >>= f = f a\n  return = W\n",
        )],
    },
    Trigger {
        flag: "-Wnoncanonical-monoid-instances",
        args: &[],
        files: &[(
            "T.hs",
            "module T (M (..)) where\n\ndata M = M\n\ninstance Semigroup M where\n  _ <> _ = M\n\ninstance Monoid M where\n  mempty = M\n  mappend _ _ = M\n",
        )],
    },
    Trigger {
        flag: "-Wunrecognised-pragmas",
        args: &[],
        files: &[(
            "T.hs",
            "{-# FROBNICATE x #-}\nmodule T (x) where\n\nx :: Int\nx = 1\n",
        )],
    },
    Trigger {
        flag: "-Wmisplaced-pragmas",
        args: &[],
        files: &[(
            "T.hs",
            "module T (x) where\n{-# LANGUAGE LambdaCase #-}\n\nx :: Int\nx = 1\n",
        )],
    },
    Trigger {
        flag: "-Wunbanged-strict-patterns",
        args: &[],
        files: &[(
            "T.hs",
            "{-# LANGUAGE MagicHash, UnboxedTuples #-}\nmodule T (f) where\n\nimport GHC.Exts (Int (I#))\n\nf :: Int\nf = let (# a, _ #) = (# 1#, 2# #) in I# a\n",
        )],
    },
];

fn scratch(name: &str) -> PathBuf {
    let tmp = std::env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into());
    let root = PathBuf::from(tmp).join(format!("haskell_tiers_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&root).expect("mkdir");
    dx_testing::without_verbatim(&std::fs::canonicalize(root).expect("canonicalize"))
}

fn write_files(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        std::fs::write(dir.join(name), text).expect("write source");
    }
}

fn run(program: &Path, dir: &Path, args: &[&str]) -> Output {
    Command::new(program)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("{}: {error}", program.display()))
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn ghc(name: &str, files: &[(&str, &str)], options: &[&str]) -> (bool, String) {
    let dir = scratch(name);
    write_files(&dir, files);
    let names: Vec<&str> = files.iter().rev().map(|(file, _)| *file).collect();
    let mut args = vec!["-fno-code", "-package-env", "-"];
    args.extend_from_slice(options);
    args.extend(names);
    let output = run(&env_file("GHC"), &dir, &args);
    (output.status.success(), text(&output))
}

fn ghc_options() -> serde_json::Value {
    let path = env_file("GHCOPTS");
    let body = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&body).expect("ghcopts json")
}

fn tier(name: &str) -> Vec<String> {
    ghc_options()[name]
        .as_array()
        .unwrap_or_else(|| panic!("{name} is not a list"))
        .iter()
        .map(|flag| flag.as_str().expect("flag is a string").to_owned())
        .collect()
}

fn ghc_warnings() -> Set {
    let dir = scratch("show_options");
    let output = run(&env_file("GHC"), &dir, &["--show-options"]);
    assert!(output.status.success(), "{}", text(&output));
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix("-W"))
        .filter(|name| {
            !name.starts_with("no-")
                && !name.starts_with("error=")
                && !name.starts_with("warn=")
                && !name.starts_with("fatal-")
                && !name.starts_with("no-error=")
        })
        .map(str::to_owned)
        .collect()
}

fn set(items: impl IntoIterator<Item = impl Into<String>>) -> Set {
    items.into_iter().map(Into::into).collect()
}

fn diff(left: &Set, right: &Set) -> Vec<String> {
    left.difference(right).cloned().collect()
}

fn unique(items: &[String], what: &str) -> Set {
    let all = set(items.iter().cloned());
    assert_eq!(all.len(), items.len(), "{what} lists a flag twice");
    all
}

fn tier_path(file: &str) -> PathBuf {
    resolve_runfiles(&format!("_main/core/quality/tiers/hlint/{file}"))
}

fn hlint_entries(file: &str) -> Vec<yaml_serde::Value> {
    let body =
        std::fs::read_to_string(tier_path(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
    yaml_serde::from_str(&body).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn entries_named(file: &str, kind: &str, key: &str) -> Vec<String> {
    hlint_entries(file)
        .iter()
        .filter_map(|entry| entry.get(kind))
        .filter_map(|body| body.get(key))
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect()
}

fn hlint(name: &str, config: &str, files: &[(&str, &str)]) -> String {
    let dir = scratch(name);
    write_files(&dir, files);
    let names: Vec<&str> = files.iter().map(|(file, _)| *file).collect();
    let config = tier_path(config);
    let config = config.to_str().expect("utf-8 path");
    let mut args = vec!["-h", config, "--no-summary", "--no-exit-code"];
    args.extend(names);
    text(&run(&env_file("HLINT"), &dir, &args))
}

fn severities(report: &str) -> Vec<String> {
    report
        .lines()
        .filter(|line| !line.starts_with(' '))
        .filter_map(|line| {
            ["Error", "Warning", "Suggestion"]
                .into_iter()
                .find(|severity| line.contains(&format!(": {severity}:")))
                .map(str::to_owned)
        })
        .collect()
}

fn hlint_groups() -> Vec<(String, bool)> {
    let bytes = std::fs::read(env_file("HLINT")).expect("read hlint");
    let body = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = body.lines().collect();
    let mut groups = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if *line != "- group:" {
            continue;
        }
        let field = |prefix: &str| {
            lines[index + 1..lines.len().min(index + 6)]
                .iter()
                .find_map(|candidate| candidate.trim().strip_prefix(prefix))
                .map(|value| value.trim().to_owned())
        };
        let (Some(name), Some(enabled)) = (field("name:"), field("enabled:")) else {
            continue;
        };
        groups.push((name, enabled == "true"));
    }
    groups
}

fn hlint_hint_names() -> Set {
    let dir = scratch("hint_names");
    let output = run(&env_file("HLINT"), &dir, &["--generate-summary-json"]);
    assert!(output.status.success(), "{}", text(&output));
    let body = std::fs::read_to_string(dir.join("hints.json")).expect("hints.json");
    let summary: serde_json::Value = serde_json::from_str(&body).expect("hint summary json");
    summary["lhs_rhs_rules"]
        .as_array()
        .expect("lhs_rhs_rules")
        .iter()
        .filter_map(|rule| rule["name"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn strict_is_weverything_minus_the_documented_exclusions() {
    let warnings = ghc_warnings();
    assert!(
        warnings.len() > 100,
        "read only {} warnings",
        warnings.len()
    );
    let excluded = set(EXCLUDED_WARNINGS.iter().map(|(name, _)| *name));
    assert_eq!(
        diff(&excluded, &warnings),
        Vec::<String>::new(),
        "unknown exclusions"
    );
    assert!(warnings.contains("everything"));
    assert!(warnings.contains(EXCLUDED_EXECUTABLE_WARNING));

    let library = tier("strict_library");
    let mut expected = vec!["-Weverything".to_owned()];
    expected.extend(
        EXCLUDED_WARNINGS
            .iter()
            .map(|(name, _)| format!("-Wno-{name}")),
    );
    assert_eq!(library, expected);
    expected.push(format!("-Wno-{EXCLUDED_EXECUTABLE_WARNING}"));
    assert_eq!(tier("strict"), expected);
}

#[test]
fn every_exclusion_is_needed_by_the_clean_fixture() {
    let (ok, report) = ghc(
        "everything",
        &[("Clean.hs", CLEAN)],
        &["-Weverything", "-Werror"],
    );
    assert!(!ok, "-Weverything alone accepts the clean fixture");
    for name in ["implicit-prelude", "missing-safe-haskell-mode", "unsafe"] {
        assert!(
            report.contains(&format!("-W{name}")),
            "{name} did not fire: {report}"
        );
    }
}

#[test]
fn strict_accepts_clean_code_and_rejects_style() {
    let mut flags = tier("strict_library");
    flags.push("-Werror".to_owned());
    let options: Vec<&str> = flags.iter().map(String::as_str).collect();
    let (clean, report) = ghc("strict_clean", &[("Clean.hs", CLEAN)], &options);
    assert!(clean, "strict rejects the clean fixture: {report}");
    let (data, report) = ghc("strict_data", &[("Shape.hs", CLEAN_DATA)], &options);
    assert!(data, "strict rejects the data fixture: {report}");
    let (dirty, report) = ghc("strict_style", &[("Style.hs", STYLE_DIRTY)], &options);
    assert!(!dirty, "strict accepts the style fixture");
    for name in [
        "missing-signatures",
        "missing-import-lists",
        "unused-imports",
    ] {
        assert!(
            report.contains(&format!("-W{name}")),
            "{name} did not fire: {report}"
        );
    }
}

#[test]
fn standard_lists_each_flag_once_and_every_flag_is_a_real_warning() {
    let standard = tier("standard");
    let names = unique(&standard, "standard");
    let warnings = ghc_warnings();
    let missing: Vec<String> = names
        .iter()
        .filter(|flag| !warnings.contains(flag.trim_start_matches("-W")))
        .cloned()
        .collect();
    assert_eq!(missing, Vec::<String>::new(), "unknown warnings");
    let triggers = set(TRIGGERS.iter().map(|trigger| trigger.flag));
    assert_eq!(
        names, triggers,
        "every standard flag needs a trigger and the reverse"
    );
}

#[test]
fn each_standard_flag_catches_its_bug_and_stays_quiet_without_it() {
    for trigger in TRIGGERS.iter().chain(STRICT_ONLY_TRIGGERS) {
        let mut quiet = vec!["-w", "-Werror"];
        quiet.extend_from_slice(trigger.args);
        let (ok, report) = ghc("trigger_quiet", trigger.files, &quiet);
        assert!(ok, "{} fixture does not compile: {report}", trigger.flag);
        let mut loud = vec!["-w", trigger.flag, "-Werror"];
        loud.extend_from_slice(trigger.args);
        let (ok, report) = ghc("trigger_loud", trigger.files, &loud);
        assert!(!ok, "{} accepts its bug: {report}", trigger.flag);
        let flag = trigger
            .flag
            .replace("-Wwarnings-deprecations", "-Wdeprecations");
        assert!(report.contains(&flag), "{}: {report}", trigger.flag);
    }
}

#[test]
fn strict_enables_the_flags_standard_leaves_out_and_standard_does_not() {
    let standard = set(tier("standard").iter().map(String::as_str));
    for trigger in STRICT_ONLY_TRIGGERS {
        assert!(
            !standard.contains(trigger.flag),
            "standard enables {}",
            trigger.flag
        );
        let mut flags = tier("strict_library");
        flags.push("-Werror".to_owned());
        let mut options: Vec<&str> = flags.iter().map(String::as_str).collect();
        options.extend_from_slice(trigger.args);
        let (ok, report) = ghc("strict_only", trigger.files, &options);
        assert!(!ok, "strict accepts {}", trigger.flag);
        let flag = trigger
            .flag
            .replace("-Wwarnings-deprecations", "-Wdeprecations");
        assert!(report.contains(&flag), "{}: {report}", trigger.flag);
    }
}

#[test]
fn standard_ignores_style_that_strict_rejects() {
    let mut flags = tier("standard");
    flags.push("-Werror".to_owned());
    let options: Vec<&str> = flags.iter().map(String::as_str).collect();
    let (ok, report) = ghc("standard_style", &[("Style.hs", STYLE_DIRTY)], &options);
    assert!(ok, "standard rejects style: {report}");
}

#[test]
fn strict_hlint_enables_every_group_minus_the_documented_exclusions() {
    let groups = hlint_groups();
    assert!(groups.len() > 10, "read only {} groups", groups.len());
    let known = set(groups.iter().map(|(name, _)| name.clone()));
    let excluded = set(EXCLUDED_GROUPS.iter().map(|(name, _)| *name));
    assert_eq!(
        diff(&excluded, &known),
        Vec::<String>::new(),
        "unknown exclusions"
    );
    let enabled: Vec<String> = entries_named("strict.yaml", "group", "name");
    let enabled_set = unique(&enabled, "strict");
    let by_default = set(groups
        .iter()
        .filter(|(_, on)| *on)
        .map(|(name, _)| name.clone()));
    let wanted: Set = known
        .iter()
        .filter(|name| !by_default.contains(*name) && !excluded.contains(*name))
        .cloned()
        .collect();
    assert_eq!(enabled_set, wanted);
}

#[test]
fn the_monomorphic_group_flags_code_that_its_rewrite_breaks() {
    let valid = "module Mono (pick) where\n\npick :: Bool -> String\npick c = if c then show (1 :: Int) else show 'a'\n";
    let rewritten = "module Mono (pick) where\n\npick :: Bool -> String\npick c = show (if c then 1 :: Int else 'a')\n";
    let (ok, report) = ghc("mono_valid", &[("Mono.hs", valid)], &["-w"]);
    assert!(ok, "{report}");
    let (ok, _) = ghc("mono_rewritten", &[("Mono.hs", rewritten)], &["-w"]);
    assert!(!ok, "the rewrite compiles");
    let dir = scratch("mono_hlint");
    write_files(&dir, &[("Mono.hs", valid)]);
    std::fs::write(
        dir.join("mono.yaml"),
        "- group: {name: monomorphic, enabled: true}\n",
    )
    .expect("config");
    let report = text(&run(
        &env_file("HLINT"),
        &dir,
        &[
            "-h",
            "mono.yaml",
            "--no-summary",
            "--no-exit-code",
            "Mono.hs",
        ],
    ));
    assert!(report.contains("Too strict if"), "{report}");
}

#[test]
fn strict_hlint_ignores_no_hint() {
    assert!(entries_named("strict.yaml", "ignore", "name").is_empty());
}

#[test]
fn standard_hlint_reports_a_file_it_cannot_parse() {
    let report = hlint(
        "standard_parse",
        "standard.yaml",
        &[("Broken.hs", "module Broken where\nmain = = 1\n")],
    );
    assert!(report.contains("Error: Parse error"), "{report}");
}

#[test]
fn standard_hlint_reports_errors_only() {
    let hints = hlint_hint_names();
    let errors = entries_named("standard.yaml", "error", "name");
    unique(&errors, "standard");
    let builtin = set(BUG_BUILTIN_HINTS.iter().copied());
    for name in &errors {
        assert!(
            hints.contains(name) || builtin.contains(name),
            "{name} is not an hlint hint"
        );
    }
    let report = hlint("standard_bug", "standard.yaml", &[("Bug.hs", BUG_HLINT)]);
    let found = severities(&report);
    assert!(found.len() >= 4, "standard misses the bugs: {report}");
    assert!(found.iter().all(|severity| severity == "Error"), "{report}");
    for hint in [
        "Avoid restricted function",
        "Avoid restricted module",
        "Missing NOINLINE pragma",
        "Using length on tuple",
    ] {
        assert!(
            report.contains(&format!("Error: {hint}")),
            "{hint}: {report}"
        );
    }
    let style = hlint(
        "standard_style",
        "standard.yaml",
        &[("Style.hs", STYLE_HLINT)],
    );
    assert_eq!(severities(&style), Vec::<String>::new(), "{style}");
}

#[test]
fn strict_hlint_reports_style_that_standard_ignores() {
    let report = hlint("strict_style", "strict.yaml", &[("Style.hs", STYLE_HLINT)]);
    assert!(report.contains("Use <>"), "{report}");
    let bug = hlint("strict_bug", "strict.yaml", &[("Bug.hs", BUG_HLINT)]);
    assert!(bug.contains("Error: Avoid restricted function"), "{bug}");
    let clean = hlint("strict_clean", "strict.yaml", &[("Clean.hs", CLEAN)]);
    assert_eq!(severities(&clean), Vec::<String>::new(), "{clean}");
}
