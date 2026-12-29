extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use dx_testing::CommandExt as _;
    use serde_json::Value;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::thread;

    use dx_test_scratch::TempDir;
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
        (
            "missing-import-lists",
            "rejects a plain import, the usual way to import hspec, a house style",
        ),
        (
            "missing-deriving-strategies",
            "rejects a plain deriving clause, a house style",
        ),
        (
            "operator-whitespace",
            "rejects operators written without spaces, a house style",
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
        (
            "extra",
            "suggests functions of the extra package, which a project may not depend on",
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

    fn scratch(name: &str) -> (TempDir, PathBuf) {
        dx_testing::canonical_tempdir(&format!("haskell_config_{name}"))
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
            .run_output()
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
        let (_scratch, dir) = scratch(name);
        write_files(&dir, files);
        let names: Vec<&str> = files.iter().rev().map(|&(file, _)| file).collect();
        let mut args = vec!["-fno-code", "-fdiagnostics-as-json", "-package-env", "-"];
        args.extend_from_slice(options);
        args.extend(names);
        let output = run(&env_file("GHC"), &dir, &args);
        (output.status.success(), text(&output))
    }

    fn diagnostics(report: &str) -> Vec<Value> {
        report
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|diagnostic| diagnostic.get("severity").is_some())
            .collect()
    }

    fn reasons(diagnostic: &Value) -> Vec<String> {
        let reason = &diagnostic["reason"];
        let flags = reason["flags"].as_array().into_iter().flatten();
        flags
            .chain(reason.get("category"))
            .filter_map(Value::as_str)
            .map(|name| format!("-W{name}"))
            .collect()
    }

    fn fired_flags(report: &str) -> Set {
        diagnostics(report).iter().flat_map(reasons).collect()
    }

    fn ghc_options() -> Value {
        let path = env_file("GHCOPTS");
        let body =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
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
        let (_scratch, dir) = scratch("show_options");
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

    fn hlint_config() -> PathBuf {
        resolve_runfiles("_main/core/quality/configs/hlint/config.yaml")
    }

    fn hlint_entries() -> Vec<Value> {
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

    fn hlint_hints(dir: &Path, config: &str, files: &[&str]) -> Vec<(String, String)> {
        let mut args = vec!["-h", config, "--json", "--no-exit-code"];
        args.extend_from_slice(files);
        let output = run(&env_file("HLINT"), dir, &args);
        let ideas: Vec<Value> = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("hlint --json: {error}: {}", text(&output)));
        ideas
            .iter()
            .map(|idea| {
                let field = |name: &str| {
                    idea[name]
                        .as_str()
                        .unwrap_or_else(|| panic!("hlint idea without {name}: {idea}"))
                        .to_owned()
                };
                (field("severity"), field("hint"))
            })
            .collect()
    }

    fn hlint(name: &str, files: &[(&str, &str)]) -> Vec<(String, String)> {
        let (_scratch, dir) = scratch(name);
        write_files(&dir, files);
        let names: Vec<&str> = files.iter().map(|&(file, _)| file).collect();
        let config_path = hlint_config();
        hlint_hints(&dir, config_path.to_str().expect("utf-8 path"), &names)
    }

    fn hints(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|&(severity, hint)| (severity.to_owned(), hint.to_owned()))
            .collect()
    }

    fn hlint_groups() -> Vec<Value> {
        let bytes = fs::read(env_file("HLINT")).expect("read hlint");
        let body = String::from_utf8_lossy(&bytes);
        body.split("\n- group:\n")
            .skip(1)
            .map(|text| {
                let group: Vec<&str> = text
                    .lines()
                    .take_while(|line| {
                        !line.contains('\0') && (line.is_empty() || line.starts_with([' ', '#']))
                    })
                    .collect();
                yaml_serde::from_str(&group.join("\n"))
                    .unwrap_or_else(|error| panic!("a group of hlint does not parse: {error}"))
            })
            .collect()
    }

    fn hlint_rules(group: &Value) -> Vec<Value> {
        group["rules"]
            .as_array()
            .unwrap_or_else(|| panic!("hlint group without rules: {group}"))
            .clone()
    }

    fn without_severity(rules: &[Value]) -> Vec<Value> {
        rules
            .iter()
            .flat_map(|rule| {
                rule.as_object()
                    .unwrap_or_else(|| panic!("hlint rule without a severity: {rule}"))
                    .values()
                    .cloned()
            })
            .collect()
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
        assert_eq!(
            fired_flags(&report),
            set([
                "-Wimplicit-prelude",
                "-Wmissing-safe-haskell-mode",
                "-Wunsafe"
            ]),
            "{report}"
        );
    }

    #[test]
    fn ghcopts_accept_clean_code_and_reject_each_trigger() {
        let flags = ghcopts("library_strict");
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
        thread::scope(|scope| {
            let options = &options;
            let checks: Vec<_> = TRIGGERS
                .iter()
                .chain([&style])
                .map(|trigger| {
                    scope.spawn(move || {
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
                            fired_flags(&loud_report).contains(&flag),
                            "{}: {loud_report}",
                            trigger.flag
                        );
                    })
                })
                .collect();
            for check in checks {
                check.join().expect("trigger thread");
            }
        });
    }

    #[test]
    fn a_misplaced_pragma_is_a_warning_with_its_location_not_a_ghc_panic() {
        let files = &[(
            "T.hs",
            "module T (x) where\n{-# LANGUAGE LambdaCase #-}\n\nx :: Int\nx = 1\n",
        )];
        let strict = ghcopts("library_strict");
        let options: Vec<&str> = strict.iter().map(String::as_str).collect();
        let (ok, report) = ghc("misplaced", files, &options);
        assert!(ok, "{report}");
        let parsed = diagnostics(&report);
        let found: Vec<(&Value, &Value, &Value, Vec<String>)> = parsed
            .iter()
            .map(|diagnostic| {
                (
                    &diagnostic["severity"],
                    &diagnostic["code"],
                    &diagnostic["span"]["start"],
                    reasons(diagnostic),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(
                &Value::from("Warning"),
                &Value::from(28007),
                &serde_json::json!({"line": 2, "column": 1}),
                vec!["-Wmisplaced-pragmas".to_owned()],
            )],
            "{report}"
        );

        let panic_free = ghcopts("panic_free");
        let without: Vec<&str> = options
            .iter()
            .copied()
            .filter(|flag| !panic_free.iter().any(|kept| kept == flag))
            .collect();
        let (panicked_ok, panicked) = ghc("misplaced_werror", files, &without);
        assert!(!panicked_ok, "{panicked}");
        assert_eq!(
            panicked
                .lines()
                .next()
                .and_then(|line| line.split_once(": "))
                .map(|(_program, message)| message),
            Some("panic! (the 'impossible' happened)"),
            "GHC reports the promoted warning without a panic now, so PANIC_FREE_GHCOPTS can go: {panicked}"
        );
    }

    #[test]
    fn hlint_config_lists_every_optional_hint_outside_the_excluded_groups() {
        let groups = hlint_groups();
        assert!(!groups.is_empty(), "read no hlint groups");
        let name = |group: &Value| group["name"].as_str().expect("a group name").to_owned();
        let excluded = set(EXCLUDED_GROUPS.iter().map(|&(group, _)| group));
        assert_eq!(
            diff(&excluded, &set(groups.iter().map(name))),
            Vec::<String>::new(),
            "unknown exclusions"
        );
        let wanted: Vec<Value> = groups
            .iter()
            .filter(|group| group["enabled"] == false && !excluded.contains(&name(group)))
            .flat_map(hlint_rules)
            .collect();
        let listed: Vec<Value> = hlint_entries()
            .iter()
            .filter_map(|entry| entry.get("group"))
            .flat_map(hlint_rules)
            .collect();
        let without = |left: &[Value], right: &[Value]| -> Vec<Value> {
            left.iter()
                .filter(|rule| !right.contains(rule))
                .cloned()
                .collect()
        };
        let listed_hints = without_severity(&listed);
        assert_eq!(
            without(&without_severity(&wanted), &listed_hints),
            Vec::<Value>::new(),
            "not listed"
        );
        assert_eq!(
            without(&listed, &wanted),
            Vec::<Value>::new(),
            "not hlint's"
        );
        let distinct = set(listed_hints.iter().map(Value::to_string));
        assert_eq!(
            distinct.len(),
            listed_hints.len(),
            "the hlint config lists a hint twice"
        );
    }

    #[test]
    fn the_monomorphic_group_flags_code_that_its_rewrite_breaks() {
        let valid = "module Mono (pick) where\n\npick :: Bool -> String\npick c = if c then show (1 :: Int) else show 'a'\n";
        let rewritten = "module Mono (pick) where\n\npick :: Bool -> String\npick c = show (if c then 1 :: Int else 'a')\n";
        let (valid_ok, valid_report) = ghc("mono_valid", &[("Mono.hs", valid)], &["-w"]);
        assert!(valid_ok, "{valid_report}");
        let (rewritten_ok, _) = ghc("mono_rewritten", &[("Mono.hs", rewritten)], &["-w"]);
        assert!(!rewritten_ok, "the rewrite compiles");
        let (_scratch, dir) = scratch("mono_hlint");
        write_files(&dir, &[("Mono.hs", valid)]);
        fs::write(
            dir.join("mono.yaml"),
            "- group: {name: monomorphic, enabled: true}\n",
        )
        .expect("config");
        assert_eq!(
            hlint_hints(&dir, "mono.yaml", &["Mono.hs"]),
            hints(&[("Warning", "Too strict if")])
        );
    }

    #[test]
    fn hlint_config_ignores_no_hint() {
        assert_eq!(entries_named("ignore", "name"), Vec::<String>::new());
    }

    #[test]
    fn hlint_config_reports_bugs_and_style() {
        for (name, source, want) in [
            (
                "Broken.hs",
                "module Broken where\nmain = = 1\n",
                hints(&[("Error", "Parse error: on input `='")]),
            ),
            (
                "Bug.hs",
                BUG_HLINT,
                hints(&[
                    ("Error", "Avoid restricted module"),
                    ("Error", "Missing NOINLINE pragma"),
                    ("Error", "Avoid restricted function"),
                    ("Error", "Avoid restricted function"),
                    ("Error", "Using length on tuple"),
                ]),
            ),
            ("Style.hs", STYLE_HLINT, hints(&[("Warning", "Use <>")])),
        ] {
            assert_eq!(hlint("hint", &[(name, source)]), want, "{name}");
        }
        assert_eq!(hlint("clean", &[("Clean.hs", CLEAN)]), hints(&[]));
    }
}
