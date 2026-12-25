use super::*;
use core::cell::Cell;
use core::iter::repeat_n;
use dx_testing::Seeded;
use std::collections::BTreeMap;
use std::path::PathBuf;

const SEEDS: usize = 3;
const EDIT_KINDS: usize = 24;

// Why: with this deal one run adds a proto directory while proto is ignored.
const DEAL: u64 = 13;

// Why: these edits undo themselves or build on their first change, so their second time is a case of its own.
const TWICE: &[usize] = &[0, 7, 8, 17, 18, 19, 21];

struct RealGazelle {
    gazelle: PathBuf,
    inner: FakeRunner,
    launched: Cell<usize>,
    output: RefCell<String>,
    vars: RefCell<BTreeMap<String, String>>,
    workspace: PathBuf,
}

impl dx_process::Runner for RealGazelle {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        let mut vars: BTreeMap<OsString, OsString> = self.inner.vars().into_iter().collect();
        vars.extend(
            self.vars
                .borrow()
                .iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value))),
        );
        vars.into_iter().collect()
    }

    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        let Some(target) = argv
            .iter()
            .find(|arg| arg.ends_with("//dx:generate") || arg.ends_with("//dx:generate_check"))
        else {
            return self.inner.run(argv, cwd, env);
        };
        self.launched.set(self.launched.get() + 1);
        let mut gazelle_args = vec!["update", "-bzlmod"];
        if target.ends_with("_check") {
            gazelle_args.extend(["-mode", "diff"]);
        }
        gazelle_args.extend(["-exclude=.dx", "-exclude=**/node_modules"]);
        let passed = argv.iter().skip_while(|arg| *arg != "--").skip(1);
        gazelle_args.extend(passed.map(String::as_str));
        let workspace = self.workspace.display().to_string();
        let vars = self.vars.borrow().clone();
        let mut envs: Vec<(&str, &str)> = vars
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        envs.extend(env);
        envs.push(("BUILD_WORKSPACE_DIRECTORY", &workspace));
        let run = dx_testing::run(&self.gazelle, &gazelle_args, &envs)?;
        *self.output.borrow_mut() = run.combined();
        Ok(dx_process::ChildStatus::new(run.status.code(), None))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Expect {
    Any,
    Hit,
    Miss,
}

struct World {
    base_linked: bool,
    deck: Vec<usize>,
    harness: Harness,
    outside: dx_test_scratch::TempDir,
    rng: Seeded,
    runner: RealGazelle,
    serial: usize,
}

impl World {
    fn new(seed: usize) -> Self {
        let harness = Harness::new(&format!("generate-differential-{seed}"));
        let outside = dx_test_scratch::tempdir("dx-generate-differential-outside-");
        let root = outside.path();
        put(root, "shared/deep/a.ex", "defmodule Shared.A do\nend\n");
        put(root, "dep/MODULE.bazel", "module(name = \"dep\")\n");
        put(root, "dep/BUILD.bazel", "");
        put(root, "dep/defs.bzl", "D = 1\n");
        put(
            root,
            "base/DO_NOT_BUILD_HERE",
            &format!("{}\n", harness.workspace.display()),
        );
        put(root, "base/execroot/_main/bazel-out/stable-status.txt", "");
        let workspace = harness.workspace.clone();
        for (rel, text) in [
            (
                "MODULE.bazel".to_owned(),
                format!(
                    "module(name = \"app\")\n\nbazel_dep(name = \"dep\", version = \"1.0\")\nlocal_path_override(\n    module_name = \"dep\",\n    path = {:?},\n)\n",
                    root.join("dep").display().to_string()
                ),
            ),
            ("MODULE.bazel.lock".to_owned(), "{}\n".to_owned()),
            ("BUILD.bazel".to_owned(), String::new()),
            ("py/main.py".to_owned(), "import os\nimport util\n".to_owned()),
            ("py/util.py".to_owned(), "x = 1\n".to_owned()),
            (
                "ex/mix.exs".to_owned(),
                "defmodule Ex.MixProject do\n  use Mix.Project\n  def project, do: [app: :ex, version: \"0.1.0\"]\nend\n".to_owned(),
            ),
            ("ex/lib/ex.ex".to_owned(), "defmodule Ex do\nend\n".to_owned()),
            ("proto/m.proto".to_owned(), "syntax = \"proto3\";\npackage p;\nmessage M {}\n".to_owned()),
            (".cache/dx/scratch/seed".to_owned(), String::new()),
        ] {
            put(&workspace, &rel, &text);
        }
        for (target, link) in [
            (root.join("shared"), "ex/lib/shared"),
            (workspace.clone(), "ex/lib/loop"),
            (workspace.join(".cache/dx"), "py/state"),
            (workspace.join(".git"), "py/gitdir"),
        ] {
            dx_os_sys_core::fs::link_dir(&target, &workspace.join(link)).expect("link a tree");
        }
        let runner = RealGazelle {
            gazelle: dx_testing::env_file("DX_GAZELLE"),
            inner: harness.runner(),
            launched: Cell::new(0),
            output: RefCell::new(String::new()),
            vars: RefCell::new(BTreeMap::new()),
            workspace,
        };
        let mut rng = Seeded::new(u64::try_from(seed).expect("seed"));
        let world = Self {
            base_linked: false,
            deck: deck(seed, &mut rng),
            harness,
            outside,
            rng,
            runner,
            serial: 0,
        };
        // Why: only a change of a host file that an earlier run recorded has to rerun generate.
        world.fetch_sdk();
        world.converge();
        world
    }

    fn workspace(&self) -> &Path {
        &self.harness.workspace
    }

    fn generate(&self, words: &[&str]) -> (i32, String, String) {
        let inv = self.harness.parse_words(words, false).expect("parse");
        self.harness.execute_with(&inv, &self.runner)
    }

    fn converge(&self) {
        if self.generate(&["generate", "--apply"]).0 != 0i32 {
            for name in self.files("py", ".py") {
                self.write(&format!("py/{name}"), "import os\n");
            }
            let (code, out, err) = self.generate(&["generate", "--apply"]);
            assert_eq!(
                code,
                0i32,
                "generate --apply converges: {out}{err}{}",
                self.runner.output.borrow()
            );
        }
        for root in [self.workspace(), self.outside.path()] {
            dx_test_scratch::settle_tree(root).expect("settle");
        }
    }

    fn forget(&self) {
        for dir in [
            dx_path::state::local_dir(self.workspace()).join(GENERATE_CLEAN),
            self.workspace().join(".git/dx"),
        ] {
            match fs::remove_file(&dir).or_else(|_| fs::remove_dir_all(&dir)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    panic!("forget {}: {error}", dir.display())
                }
                _ => {}
            }
        }
    }

    fn files(&self, dir: &str, suffix: &str) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(self.workspace().join(dir))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| name.ends_with(suffix))
                    .collect()
            })
            .unwrap_or_default();
        found.sort();
        found
    }

    fn pick(&mut self, items: &[String]) -> Option<String> {
        self.rng.pick(items).cloned()
    }

    fn word(&mut self) -> String {
        format!("w{}", self.rng.below(1000))
    }

    fn write(&self, rel: &str, text: &str) {
        dx_test_scratch::write_settled(self.workspace(), rel, text).expect("write");
    }

    fn write_outside(&self, rel: &str, text: &str) {
        dx_test_scratch::write_settled(self.outside.path(), rel, text).expect("write");
    }

    fn fetch_sdk(&self) {
        let text = format!("sdk{}\n", self.serial);
        self.write_outside("sdk.conf", &text);
        host_inputs::fetch(
            &self.harness.query.output_base,
            &host_inputs::file_input(&self.outside.path().join("sdk.conf"), &text),
        );
    }

    fn edit(&mut self) -> Option<(String, Expect)> {
        let link = self.workspace().join("py/bazel-out");
        if self.base_linked {
            fs::remove_file(&link)
                .or_else(|_| fs::remove_dir(&link))
                .expect("unlink the output base");
            self.base_linked = false;
            return Some(("unlink py/bazel-out".to_owned(), Expect::Miss));
        }
        let python = self.files("py", ".py");
        let edit = match self.deck.pop()? {
            0 => {
                let modules: Vec<String> = python
                    .iter()
                    .map(|name| name.trim_end_matches(".py").to_owned())
                    .collect();
                let target = self.pick(&python).unwrap_or_else(|| "main.py".to_owned());
                let import = self.pick(&modules).unwrap_or_else(|| "os".to_owned());
                let text = format!("import {import}\n{} = 1\n", self.word());
                self.write(&format!("py/{target}"), &text);
                (format!("edit py/{target}"), Expect::Any)
            }
            1 => {
                let name = format!("{}.py", self.word());
                self.write(&format!("py/{name}"), "import util\n");
                (format!("add py/{name}"), Expect::Miss)
            }
            2 if python.len() > 1 => {
                let target = self.pick(&python).expect("a python file");
                fs::remove_file(self.workspace().join("py").join(&target)).expect("delete");
                (format!("delete py/{target}"), Expect::Miss)
            }
            3 => {
                let target = self.pick(&python).unwrap_or_else(|| "main.py".to_owned());
                let to = format!("{}.py", self.word());
                let py = self.workspace().join("py");
                if fs::rename(py.join(&target), py.join(&to)).is_err() {
                    self.write(&format!("py/{to}"), "x = 2\n");
                }
                (format!("rename py/{target} to {to}"), Expect::Miss)
            }
            4 => {
                let text = format!("defmodule Shared.A do\n  def {}, do: 1\nend\n", self.word());
                self.write_outside("shared/deep/a.ex", &text);
                ("edit the linked shared/deep/a.ex".to_owned(), Expect::Miss)
            }
            5 => {
                let name = self.word();
                self.write_outside(
                    &format!("shared/deep/{name}.ex"),
                    "defmodule Shared.N do\nend\n",
                );
                (
                    format!("add the linked shared/deep/{name}.ex"),
                    Expect::Miss,
                )
            }
            6 => {
                let dir = format!("proto_{}", self.word());
                self.write(
                    &format!("{dir}/m.proto"),
                    "syntax = \"proto3\";\npackage q;\nmessage N {}\n",
                );
                (format!("add {dir}/m.proto"), Expect::Miss)
            }
            7 => {
                let excluded = self.pick(&python).unwrap_or_else(|| "util.py".to_owned());
                let current =
                    fs::read_to_string(self.workspace().join("py/BUILD.bazel")).unwrap_or_default();
                let text = if current.contains("# gazelle:exclude") {
                    current
                        .lines()
                        .filter(|line| !line.starts_with("# gazelle:exclude"))
                        .flat_map(|line| [line, "\n"])
                        .collect()
                } else {
                    format!("# gazelle:exclude {excluded}\n{current}")
                };
                self.write("py/BUILD.bazel", &text);
                (
                    "toggle an exclude in py/BUILD.bazel".to_owned(),
                    Expect::Miss,
                )
            }
            8 => {
                let ignored =
                    fs::read_to_string(self.workspace().join("REPO.bazel")).unwrap_or_default();
                let text = if ignored.contains("proto") {
                    ""
                } else {
                    "ignore_directories([\"proto\"])\n"
                };
                self.write("REPO.bazel", text);
                ("toggle proto in REPO.bazel".to_owned(), Expect::Miss)
            }
            9 => {
                let text = format!("D = {}\n", self.rng.below(1000));
                self.write_outside("dep/defs.bzl", &text);
                ("edit the overridden dep/defs.bzl".to_owned(), Expect::Miss)
            }
            10 => {
                let module =
                    fs::read_to_string(self.workspace().join("MODULE.bazel")).expect("module");
                let (_, rest) = module.split_once('\n').expect("a module line");
                let text = format!(
                    "module(name = \"app\", version = \"{}\")\n{rest}",
                    self.rng.below(1000)
                );
                self.write("MODULE.bazel", &text);
                ("bump the MODULE.bazel version".to_owned(), Expect::Miss)
            }
            11 => {
                let text = format!(
                    "{{\"lockFileVersion\": 24, \"moduleExtensions\": {{\"//:e.bzl%e\": {{\"general\": {{\"recordedInputs\": [\"ENV:DX_DIFFERENTIAL_{} \\u0000\"]}}}}}}}}\n",
                    self.rng.below(1000)
                );
                self.write("MODULE.bazel.lock", &text);
                (
                    "record an env var in MODULE.bazel.lock".to_owned(),
                    Expect::Miss,
                )
            }
            12 => {
                let text = format!("build --jobs={}\n", self.rng.below(64) + 1);
                self.write(".bazelrc", &text);
                ("edit .bazelrc".to_owned(), Expect::Miss)
            }
            13 => {
                let text = fs::read_to_string(self.workspace().join("ex/lib/ex.ex")).expect("ex");
                let word = self.word();
                self.write("ex/lib/ex.ex", &format!("# {word}\n{text}"));
                ("comment ex/lib/ex.ex".to_owned(), Expect::Miss)
            }
            14 => {
                let target = self.pick(&python).unwrap_or_else(|| "main.py".to_owned());
                let rel = format!("py/{target}");
                let text = fs::read_to_string(self.workspace().join(&rel)).unwrap_or_default();
                self.write(&rel, &text);
                (format!("rewrite {rel} unchanged"), Expect::Miss)
            }
            15 => {
                let word = self.word();
                self.write(&format!(".cache/dx/scratch/{word}"), &word);
                (format!("write .cache/dx/scratch/{word}"), Expect::Hit)
            }
            16 => {
                let word = self.word();
                self.write(&format!(".git/info/{word}"), &word);
                (format!("write .git/info/{word}"), Expect::Hit)
            }
            17 => {
                let lock = self.workspace().join("MODULE.bazel.lock");
                if lock.exists() {
                    fs::remove_file(&lock).expect("delete the lock");
                    ("delete MODULE.bazel.lock".to_owned(), Expect::Miss)
                } else {
                    self.write("MODULE.bazel.lock", "{}\n");
                    ("restore MODULE.bazel.lock".to_owned(), Expect::Miss)
                }
            }
            18 => {
                let rc = fs::read_to_string(self.workspace().join(".bazelrc")).unwrap_or_default();
                if rc.contains("--lockfile_mode=off") {
                    ("keep --lockfile_mode=off".to_owned(), Expect::Hit)
                } else {
                    self.write(".bazelrc", &format!("common --lockfile_mode=off\n{rc}"));
                    ("turn the lockfile off".to_owned(), Expect::Miss)
                }
            }
            19 => {
                self.serial += 1;
                let value = self.serial.to_string();
                let _old = self
                    .runner
                    .vars
                    .borrow_mut()
                    .insert("DX_DIFFERENTIAL_REPO_ENV".to_owned(), value.clone());
                (
                    format!("set a repository rule's variable to {value}"),
                    Expect::Miss,
                )
            }
            20 => {
                let word = self.word();
                self.write_outside(&format!("base/execroot/_main/bazel-out/{word}"), &word);
                let target = self.outside.path().join("base/execroot/_main/bazel-out");
                dx_os_sys_core::fs::link_dir(&target, &link).expect("link the output base");
                self.base_linked = true;
                (
                    format!("link py/bazel-out into the output base with {word}"),
                    Expect::Miss,
                )
            }
            21 => {
                self.serial += 1;
                let word = format!("mirror{}", self.serial);
                self.write_outside("downloader.cfg", &format!("rewrite (.*) {word}/$1\n"));
                let path = self.outside.path().join("downloader.cfg");
                let _old = self.runner.vars.borrow_mut().insert(
                    dx_process_core::DOWNLOADER_CONFIG_ENV.to_owned(),
                    path.display().to_string(),
                );
                (
                    format!("point the downloader config at {word}"),
                    Expect::Miss,
                )
            }
            22 => {
                self.serial += 1;
                self.fetch_sdk();
                (
                    format!(
                        "change a fetched repository's host file to sdk{}",
                        self.serial
                    ),
                    Expect::Miss,
                )
            }
            _ => ("nothing".to_owned(), Expect::Hit),
        };
        Some(edit)
    }
}

fn deck(seed: usize, rng: &mut Seeded) -> Vec<usize> {
    let dealt = shuffled((0..EDIT_KINDS).collect(), &mut Seeded::new(DEAL));
    let kinds = dealt
        .into_iter()
        .skip(seed % SEEDS)
        .step_by(SEEDS)
        .flat_map(|kind| repeat_n(kind, 1 + usize::from(TWICE.contains(&kind))));
    shuffled(kinds.collect(), rng)
}

fn shuffled(mut left: Vec<usize>, rng: &mut Seeded) -> Vec<usize> {
    let mut mixed = Vec::with_capacity(left.len());
    while !left.is_empty() {
        mixed.push(left.swap_remove(rng.below(left.len())));
    }
    mixed
}

fn put(root: &Path, rel: &str, text: &str) {
    dx_test_scratch::write_settled(root, rel, text).expect("write");
}

fn tree(root: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![PathBuf::new()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = fs::read_dir(root.join(&dir)) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let rel = dir.join(entry.file_name());
            if rel == Path::new(".git") || rel == Path::new(".cache/dx") {
                continue;
            }
            let kind = entry.file_type().expect("file type");
            if kind.is_dir() {
                dirs.push(rel);
            } else if kind.is_file() {
                let bytes = fs::read(root.join(&rel)).expect("read");
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let _old = files.insert(rel.display().to_string(), text);
            } else {
                let target = fs::read_link(root.join(&rel)).expect("link");
                let _old = files.insert(rel.display().to_string(), target.display().to_string());
            }
        }
    }
    files
}

fn changed(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Vec<String> {
    before
        .keys()
        .chain(after.keys())
        .filter(|rel| before.get(*rel) != after.get(*rel))
        .map(|rel| format!("{rel}: {:?} -> {:?}", before.get(rel), after.get(rel)))
        .collect()
}

fn differential(seed: usize) {
    let mut world = World::new(seed);
    let mut clean = false;
    let mut hits = 0usize;
    let mut step = 0usize;
    while let Some((edit, expect)) = world.edit() {
        step += 1;
        let unkeyed = world.base_linked;
        let label = format!("seed {seed} step {step} ({edit})");
        let before = (tree(world.workspace()), tree(world.outside.path()));
        let launched = world.runner.launched.get();
        let first = world.generate(&["generate", "--output=json"]);
        let hit = world.runner.launched.get() == launched;
        // Why: a run that launched generate is the full run, so only a skipped one needs a second run to compare with.
        let full = if hit {
            hits += 1;
            world.forget();
            let full = world.generate(&["generate", "--output=json"]);
            assert!(
                world.runner.launched.get() > launched,
                "{label}: the full run launches generate"
            );
            assert_eq!(first, full, "{label}: the skipped run matches the full run");
            full
        } else {
            first
        };
        let after = (tree(world.workspace()), tree(world.outside.path()));
        let mut edits = changed(&before.0, &after.0);
        edits.extend(changed(&before.1, &after.1));
        assert!(
            edits.is_empty(),
            "{label}: a check writes no file: {edits:#?}"
        );
        match expect {
            _ if unkeyed => assert!(!hit, "{label}: a link into the output base always reruns"),
            Expect::Miss => assert!(!hit, "{label}: an edit the run reads reruns generate"),
            Expect::Hit if clean => {
                assert!(hit, "{label}: an unchanged clean workspace is skipped");
            }
            Expect::Any | Expect::Hit => {}
        }
        clean = full.0 == 0i32;
        if unkeyed || !clean {
            // Why: such a run stores nothing, and an edit back to an earlier step would hit what that step stored.
            world.forget();
        }
        if clean && unkeyed {
            let before_again = world.runner.launched.get();
            let _again = world.generate(&["generate", "--output=json"]);
            assert!(
                world.runner.launched.get() > before_again,
                "{label}: a link into the output base is never remembered"
            );
        } else if clean {
            let remembered = world.runner.launched.get();
            let again = world.generate(&["generate", "--output=json"]);
            assert_eq!(
                world.runner.launched.get(),
                remembered,
                "{label}: a clean run is remembered"
            );
            assert_eq!(
                again, full,
                "{label}: the remembered run replays the full run"
            );
            hits += 1;
        } else {
            world.converge();
        }
    }
    assert!(hits > 0, "seed {seed}: no step was skipped");
}

#[test]
fn a_skipped_check_matches_the_full_run_after_random_edits_seed_1() {
    differential(1);
}

#[test]
fn a_skipped_check_matches_the_full_run_after_random_edits_seed_2() {
    differential(2);
}

#[test]
fn a_skipped_check_matches_the_full_run_after_random_edits_seed_3() {
    differential(3);
}
