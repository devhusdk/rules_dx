#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Pins the shipped Haskell config to the pinned GHC's and hlint's own rule lists.
//!
//! The GHC flags are `-Weverything` minus the documented exclusions and the hlint config enables
//! every group the pinned binary embeds minus the documented exclusions, so a toolchain upgrade that
//! adds a warning or a group is picked up without edits and a renamed one fails here.
extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use serde_json::Value;
    use std::path::{Path, PathBuf};
    use std::{env, fs, process};
    use std::process::{Command, Output};

    use dx_testing::{env_file, resolve_runfiles};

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

    const CLEAN: &str = "module Clean (greet) where\n\nimport Data.List (intercalate)\n\n-- | Greets everyone.\ngreet :: [String] -> String\ngreet = intercalate \", \"\n";

    const CLEAN_DATA: &str = "module Shape (Shape (Circle, Square), describe) where\n\nimport qualified Data.List as List\n\n-- | A shape.\ndata Shape = Circle Int | Square Int\n\n-- | Names the shapes.\ndescribe :: [Shape] -> String\ndescribe shapes = List.intercalate \",\" (fmap name shapes)\n  where\n    name (Circle _) = \"circle\"\n    name (Square _) = \"square\"\n";

    const STYLE_DIRTY: &str =
        "module Style (greet) where\n\nimport Data.List\n\ngreet name = \"hello \" ++ name\n";

    const BUG_HLINT: &str = "module Bug (counter, firstOf, tupleLen) where\n\nimport Data.IORef (IORef, newIORef)\nimport System.IO.Unsafe (unsafePerformIO)\n\ncounter :: IORef Int\ncounter = unsafePerformIO (newIORef 0)\n\nfirstOf :: [Int] -> Int\nfirstOf = head\n\ntupleLen :: Int\ntupleLen = length (1 :: Int, 2 :: Int)\n";

    const STYLE_HLINT: &str = "module Style (greet, check) where\n\ngreet :: String -> String\ngreet name = \"hello \" ++ name\n\ncheck :: Bool -> IO ()\ncheck ok = if ok then pure () else fail \"no\"\n";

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

    type Set = BTreeSet<String>;

    struct Trigger {
        args: &'static [&'static str],
        files: &'static [(&'static str, &'static str)],
        flag: &'static str,
    }

    fn scratch(name: &str) -> PathBuf {
        let tmp = env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into());
        let root = PathBuf::from(tmp).join(format!("haskell_config_{}_{name}", process::id()));
        fs::create_dir_all(&root).expect("mkdir");
        dx_testing::without_verbatim(&fs::canonicalize(root).expect("canonicalize"))
    }

    fn write_files(dir: &Path, files: &[(&str, &str)]) {
        for &(name, text) in files {
            fs::write(dir.join(name), text).expect("write source");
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
        let names: Vec<&str> = files.iter().rev().map(|&(file, _)| file).collect();
        let mut args = vec!["-fno-code", "-package-env", "-"];
        args.extend_from_slice(options);
        args.extend(names);
        let output = run(&env_file("GHC"), &dir, &args);
        (output.status.success(), text(&output))
    }

    fn ghc_options() -> Value {
        let path = env_file("GHCOPTS");
        let body = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        serde_json::from_str(&body).expect("ghcopts json")
    }

    fn ghcopts(name: &str) -> Vec<String> {
        ghc_options()
            .get(name)
            .and_then(Value::as_array)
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

    fn hlint_config() -> PathBuf {
        resolve_runfiles("_main/core/quality/configs/hlint/config.yaml")
    }

    fn hlint_entries() -> Vec<yaml_serde::Value> {
        let body = fs::read_to_string(hlint_config()).expect("the hlint config is readable");
        yaml_serde::from_str(&body).expect("the hlint config parses")
    }

    fn entries_named(kind: &str, key: &str) -> Vec<String> {
        hlint_entries()
            .iter()
            .filter_map(|entry| entry.get(kind))
            .filter_map(|body| body.get(key))
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect()
    }

    fn hlint(name: &str, files: &[(&str, &str)]) -> String {
        let dir = scratch(name);
        write_files(&dir, files);
        let names: Vec<&str> = files.iter().map(|&(file, _)| file).collect();
        let config_path = hlint_config();
        let config = config_path.to_str().expect("utf-8 path");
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
        let bytes = fs::read(env_file("HLINT")).expect("read hlint");
        let body = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = body.lines().collect();
        let mut groups = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            if *line != "- group:" {
                continue;
            }
            let field = |prefix: &str| {
                lines
                    .iter()
                    .skip(index.saturating_add(1))
                    .take(5)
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

    #[test]
    fn ghcopts_are_weverything_minus_the_documented_exclusions() {
        let warnings = ghc_warnings();
        assert!(
            warnings.len() > 100,
            "read only {} warnings",
            warnings.len()
        );
        let excluded = set(EXCLUDED_WARNINGS.iter().map(|&(name, _)| name));
        assert_eq!(
            diff(&excluded, &warnings),
            Vec::<String>::new(),
            "unknown exclusions"
        );
        assert!(warnings.contains("everything"));
        assert!(warnings.contains(EXCLUDED_EXECUTABLE_WARNING));

        let library = ghcopts("library");
        let mut expected = vec!["-Weverything".to_owned()];
        expected.extend(
            EXCLUDED_WARNINGS
                .iter()
                .map(|&(name, _)| format!("-Wno-{name}")),
        );
        assert_eq!(library, expected);
        expected.push(format!("-Wno-{EXCLUDED_EXECUTABLE_WARNING}"));
        assert_eq!(ghcopts("binary"), expected);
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
    fn ghcopts_accept_clean_code_and_reject_each_trigger() {
        let mut flags = ghcopts("library");
        flags.push("-Werror".to_owned());
        let options: Vec<&str> = flags.iter().map(String::as_str).collect();
        for (name, source) in [("Clean.hs", CLEAN), ("Shape.hs", CLEAN_DATA)] {
            let (ok, report) = ghc("clean", &[(name, source)], &options);
            assert!(ok, "the ghcopts reject {name}: {report}");
        }
        let style = Trigger {
            flag: "-Wmissing-signatures",
            args: &[],
            files: &[("Style.hs", STYLE_DIRTY)],
        };
        for trigger in TRIGGERS.iter().chain([&style]) {
            let mut quiet = vec!["-w", "-Werror"];
            quiet.extend_from_slice(trigger.args);
            let (ok, report) = ghc("trigger_quiet", trigger.files, &quiet);
            assert!(ok, "{} fixture does not compile: {report}", trigger.flag);
            let mut loud = options.clone();
            loud.extend_from_slice(trigger.args);
            let (loud_ok, loud_report) = ghc("trigger", trigger.files, &loud);
            assert!(!loud_ok, "the ghcopts accept {}", trigger.flag);
            let flag = trigger
                .flag
                .replace("-Wwarnings-deprecations", "-Wdeprecations");
            assert!(
                loud_report.contains(&flag),
                "{}: {loud_report}",
                trigger.flag
            );
        }
    }

    #[test]
    fn hlint_config_enables_every_group_minus_the_documented_exclusions() {
        let groups = hlint_groups();
        assert!(groups.len() > 10, "read only {} groups", groups.len());
        let known = set(groups.iter().map(|group| group.0.clone()));
        let excluded = set(EXCLUDED_GROUPS.iter().map(|&(name, _)| name));
        assert_eq!(
            diff(&excluded, &known),
            Vec::<String>::new(),
            "unknown exclusions"
        );
        let enabled: Vec<String> = entries_named("group", "name");
        let enabled_set = unique(&enabled, "the hlint config");
        let by_default = set(groups
            .iter()
            .filter(|group| group.1)
            .map(|group| group.0.clone()));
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
        let (valid_ok, valid_report) = ghc("mono_valid", &[("Mono.hs", valid)], &["-w"]);
        assert!(valid_ok, "{valid_report}");
        let (rewritten_ok, _) = ghc("mono_rewritten", &[("Mono.hs", rewritten)], &["-w"]);
        assert!(!rewritten_ok, "the rewrite compiles");
        let dir = scratch("mono_hlint");
        write_files(&dir, &[("Mono.hs", valid)]);
        fs::write(
            dir.join("mono.yaml"),
            "- group: {name: monomorphic, enabled: true}\n",
        )
        .expect("config");
        let hlint_report = text(&run(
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
        assert!(
            hlint_report.contains("Too strict if"),
            "{hlint_report}"
        );
        let excluded = set(EXCLUDED_WARNINGS.iter().map(|&(name, _)| name));
        assert_eq!(
            diff(&excluded, &warnings),
            Vec::<String>::new(),
            "unknown exclusions"
        );
        assert!(warnings.contains("everything"));
        assert!(warnings.contains(EXCLUDED_EXECUTABLE_WARNING));

        let library = ghcopts("library");
        let mut expected = vec!["-Weverything".to_owned()];
        expected.extend(
            EXCLUDED_WARNINGS
                .iter()
                .map(|&(name, _)| format!("-Wno-{name}")),
        );
        assert_eq!(library, expected);
        expected.push(format!("-Wno-{EXCLUDED_EXECUTABLE_WARNING}"));
        assert_eq!(ghcopts("binary"), expected);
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
    fn ghcopts_accept_clean_code_and_reject_each_trigger() {
        let mut flags = ghcopts("library");
        flags.push("-Werror".to_owned());
        let options: Vec<&str> = flags.iter().map(String::as_str).collect();
        for (name, source) in [("Clean.hs", CLEAN), ("Shape.hs", CLEAN_DATA)] {
            let (ok, report) = ghc("clean", &[(name, source)], &options);
            assert!(ok, "the ghcopts reject {name}: {report}");
        }
        let style = Trigger {
            flag: "-Wmissing-signatures",
            args: &[],
            files: &[("Style.hs", STYLE_DIRTY)],
        };
        for trigger in TRIGGERS.iter().chain([&style]) {
            let mut quiet = vec!["-w", "-Werror"];
            quiet.extend_from_slice(trigger.args);
            let (quiet_ok, quiet_report) = ghc("trigger_quiet", trigger.files, &quiet);
            assert!(
                quiet_ok,
                "{} fixture does not compile: {quiet_report}",
                trigger.flag
            );
            let mut loud = options.clone();
            loud.extend_from_slice(trigger.args);
            let (loud_ok, loud_report) = ghc("trigger", trigger.files, &loud);
            assert!(!loud_ok, "the ghcopts accept {}", trigger.flag);
            let flag = trigger
                .flag
                .replace("-Wwarnings-deprecations", "-Wdeprecations");
            assert!(
                loud_report.contains(&flag),
                "{}: {loud_report}",
                trigger.flag
            );
        }
    }

    #[test]
    fn hlint_config_enables_every_group_minus_the_documented_exclusions() {
        let groups = hlint_groups();
        assert!(groups.len() > 10, "read only {} groups", groups.len());
        let known = set(groups.iter().map(|entry| entry.0.clone()));
        let excluded = set(EXCLUDED_GROUPS.iter().map(|&(name, _)| name));
        assert_eq!(
            diff(&excluded, &known),
            Vec::<String>::new(),
            "unknown exclusions"
        );
        let enabled: Vec<String> = entries_named("group", "name");
        let enabled_set = unique(&enabled, "the hlint config");
        let by_default = set(groups
            .iter()
            .filter(|entry| entry.1)
            .map(|entry| entry.0.clone()));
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
        let (rewritten_ok, _) = ghc("mono_rewritten", &[("Mono.hs", rewritten)], &["-w"]);
        assert!(!rewritten_ok, "the rewrite compiles");
        let dir = scratch("mono_hlint");
        write_files(&dir, &[("Mono.hs", valid)]);
        fs::write(
            dir.join("mono.yaml"),
            "- group: {name: monomorphic, enabled: true}\n",
        )
        .expect("config");
        let hlint_report = text(&run(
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
        assert!(hlint_report.contains("Too strict if"), "{hlint_report}");
    }

    #[test]
    fn hlint_config_ignores_no_hint() {
        assert_eq!(entries_named("ignore", "name"), Vec::<String>::new());
    }

    #[test]
    fn hlint_config_reports_bugs_and_style() {
        for (name, source, hint) in [
            (
                "Broken.hs",
                "module Broken where\nmain = = 1\n",
                "Error: Parse error",
            ),
            ("Bug.hs", BUG_HLINT, "Error: Avoid restricted function"),
            ("Style.hs", STYLE_HLINT, "Use <>"),
        ] {
            let report = hlint("hint", &[(name, source)]);
            assert!(report.contains(hint), "{hint}: {report}");
        }
        let clean = hlint("clean", &[("Clean.hs", CLEAN)]);
        assert_eq!(severities(&clean), Vec::<String>::new(), "{clean}");
    }

    #[test]
    fn hlint_config_ignores_no_hint() {
        assert_eq!(entries_named("ignore", "name"), Vec::<String>::new());
    }

    #[test]
    fn hlint_config_reports_bugs_and_style() {
        for (name, source, hint) in [
            ("Broken.hs", "module Broken where\nmain = = 1\n", "Error: Parse error"),
            ("Bug.hs", BUG_HLINT, "Error: Avoid restricted function"),
            ("Style.hs", STYLE_HLINT, "Use <>"),
        ] {
            let report = hlint("hint", &[(name, source)]);
            assert!(report.contains(hint), "{hint}: {report}");
        }
        let clean = hlint("clean", &[("Clean.hs", CLEAN)]);
        assert_eq!(severities(&clean), Vec::<String>::new(), "{clean}");
    }
}
