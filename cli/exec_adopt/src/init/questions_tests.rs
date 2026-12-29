use super::{Questions, asks};
use crate::config::tool_config;
use crate::prompt::Prompt;
use crate::prompt::tests::{Script, typed};
use crate::test_support::{
    BAZEL_PIN, BAZELISK, Bazels, PATCHES, STALE_BAZEL, adopt, invocation, run, run_bazels,
};
use alloc::collections::BTreeSet;
use console::Key;
use dx_plan::args::{Agent, Ci, Invocation};
use dx_process::root_lock::ROOT_LOCK;
use dx_worktree::setup;
use std::fs;
use std::path::Path;

const HOST: &str = "linux_x86_64";
const LICENSED_HOST: &str = "windows_x86_64";

struct Asked {
    chosen: Result<Invocation, i32>,
    err: String,
    screen: Script,
}

impl Asked {
    fn chosen(&self) -> &Invocation {
        match self.chosen {
            Ok(ref chosen) => chosen,
            Err(code) => panic!("exit {code}: {}\n{}", self.err, self.screen.shown),
        }
    }

    fn listed(&self, label: &str) -> BTreeSet<&str> {
        self.screen
            .shown
            .split(&format!("\n{label} "))
            .nth(1)
            .unwrap_or_default()
            .lines()
            .take_while(|line| !line.is_empty())
            .filter_map(|line| line.strip_prefix("    "))
            .collect()
    }

    fn exit(&self) -> i32 {
        *self.chosen.as_ref().expect_err("dx init stops here")
    }
}

fn ask_on(platform: &str, words: &[&str], root: &Path, keys: &[Key]) -> Asked {
    ask_with(platform, words, root, Script::new(keys))
}

fn ask_with(platform: &str, words: &[&str], root: &Path, mut screen: Script) -> Asked {
    dx_test_git::pin_git();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let chosen = Questions {
        err: &mut err,
        out: &mut out,
        patches: PATCHES,
        platform: Some(platform),
        prompt: Prompt::new(&mut screen, false),
        workspace: root,
    }
    .answered(&invocation(words));
    Asked {
        chosen,
        err: String::from_utf8(err).expect("stderr"),
        screen,
    }
}

fn ask(words: &[&str], root: &Path, keys: &[Key]) -> Asked {
    ask_on(HOST, words, root, keys)
}

fn is_empty(root: &Path) -> bool {
    fs::read_dir(root).expect("root").next().is_none()
}

fn enters(count: usize) -> Vec<Key> {
    vec![Key::Enter; count]
}

fn enters_then_yes(count: usize) -> Vec<Key> {
    [enters(count), typed("y")].concat()
}

#[test]
fn only_a_text_check_at_a_terminal_outside_ci_asks() {
    for (words, ci, terminal, expected) in [
        (&["init"][..], false, true, true),
        (&["init", "demo", "--ci=none"], false, true, true),
        (&["init"], true, true, false),
        (&["init"], false, false, false),
        (&["init", "--apply"], false, true, false),
        (&["init", "--quiet"], false, true, false),
        (&["init", "--output=json"], false, true, false),
        (&["status"], false, true, false),
    ] {
        assert_eq!(
            asks(&invocation(words), ci, terminal),
            expected,
            "{words:?} ci={ci} terminal={terminal}"
        );
    }
}

#[test]
fn the_choices_write_what_the_same_flags_write() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-");
    let root = scratch.path();
    let picks = vec![Key::Char(' '), Key::Enter, Key::ArrowDown, Key::Enter];
    let keys = [picks, typed("n"), typed("y")].concat();
    let asked = ask(&["init"], root, &keys);
    let chosen = asked.chosen();
    assert!(is_empty(root), "questions wrote files");
    assert_eq!(chosen.agents, [Agent::Claude]);
    assert_eq!(chosen.ci, Some(Ci::Gitlab));
    assert!(chosen.applies() && chosen.no_generate);

    let command = asked
        .screen
        .shown
        .lines()
        .find_map(|line| line.strip_prefix("  dx "))
        .expect("command");
    let words: Vec<&str> = command.split(' ').collect();
    let flags = dx_test_scratch::tempdir("dx-init-flags-");
    let (flag_code, flag_out, flag_err) = run(&invocation(&words), flags.path());
    let (code, out, err) = run(chosen, root);
    assert_eq!((code, flag_code), (0i32, 0i32), "{err}{flag_err}");
    assert_eq!(out, flag_out);
    assert!(root.join(".claude/settings.json").is_file());
    assert!(root.join(".gitlab-ci.yml").is_file());
    assert!(!root.join(".github/workflows/ci.yml").exists());
}

type Case<'text> = (
    &'text str,
    &'text [(&'text str, &'text str)],
    &'text [&'text str],
    &'text [&'text str],
);

#[test]
fn the_summary_lists_exactly_the_files_that_the_write_touches() {
    let module = format!(
        "bazel_dep(name = \"rules_dx\", version = \"{}\")\n",
        dx_adopt::MODULE_VERSION
    );
    let allow_only = {
        let mut settings: serde_json::Value =
            serde_json::from_str(&setup::settings_text(&setup::CLAUDE)).expect("settings");
        let _allowed = settings
            .as_object_mut()
            .and_then(|object| object.remove("permissions"));
        settings.to_string()
    };
    let module = module.as_str();
    let ignore = dx_adopt::preset_files()
        .into_iter()
        .find_map(|(path, text)| (path == dx_generate::GITIGNORE).then_some(text))
        .expect("ignore lines");
    let ruff = tool_config("ruff").expect("ruff").root_text;
    let cases: [Case<'_>; 8] = [
        ("fresh", &[], &[], &[]),
        (
            "module",
            &[("MODULE.bazel", module)],
            &["MODULE.bazel"],
            &[],
        ),
        (
            "hub",
            &[
                ("MODULE.bazel", "module(name = \"app\")\n"),
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("Cargo.lock", "version = 4\n"),
            ],
            &["MODULE.bazel"],
            &[],
        ),
        (
            "hooks",
            &[
                (".codex/hooks.json", "{}\n"),
                (".gemini/settings.json", "[]\n"),
            ],
            &[".codex/hooks.json"],
            &[],
        ),
        (
            "allow",
            &[(".claude/settings.json", &allow_only)],
            &[".claude/settings.json"],
            &[],
        ),
        (
            "stale",
            &[
                ("MODULE.bazel", module),
                (".dx/old/stale.toml", "old\n"),
                ("third_party/rules_dx/old.patch", "old\n"),
                ("third_party/rules_dx/BUILD.bazel", "old\n"),
            ],
            &["MODULE.bazel", "third_party/rules_dx/BUILD.bazel"],
            &[".dx/old/stale.toml", "third_party/rules_dx/old.patch"],
        ),
        (
            "pin",
            &[
                ("MODULE.bazel", module),
                (BAZEL_PIN, STALE_BAZEL),
                (ROOT_LOCK, "{}\n"),
            ],
            &["MODULE.bazel", BAZEL_PIN, ROOT_LOCK],
            &[],
        ),
        (
            "roots",
            &[
                ("MODULE.bazel", module),
                (dx_generate::GITIGNORE, &ignore),
                ("biome.json", "{}\n"),
                (".cache/dx/config/biome/root.json", "{}\n"),
                ("ruff.toml", ruff),
            ],
            &[
                "MODULE.bazel",
                dx_generate::GITIGNORE,
                "biome.json",
                ".cache/dx/config/biome/root.json",
            ],
            &["ruff.toml"],
        ),
    ];
    for (case, files, changed, removed) in cases {
        for dir in ["", "demo"] {
            let scratch = dx_test_scratch::tempdir("dx-init-ask-summary-");
            let root = scratch.path();
            for (path, text) in files {
                dx_testing::write(&root.join(dir).join(path), text);
            }
            let mut words = vec!["init", "--ci=none", "--no-generate"];
            if !dir.is_empty() {
                words.push(dir);
            }
            let asks_for_dir = dir.is_empty()
                && !files.is_empty()
                && files.iter().all(|file| file.0 != "MODULE.bazel");
            let keys = enters_then_yes(1 + usize::from(asks_for_dir));
            let asked = ask(&words, root, &keys);
            let shown = |label: &str| asked.listed(label);
            assert_eq!(shown("Change"), changed.iter().copied().collect(), "{case}");
            assert_eq!(shown("Delete"), removed.iter().copied().collect(), "{case}");
            assert!(shown("Create").is_disjoint(&shown("Change")), "{case}");

            let (code, out, err) = run_bazels(asked.chosen(), root, &Bazels::only(BAZELISK));
            assert_eq!(code, 0i32, "{case}: {err}");
            let below = |verb: &str| -> BTreeSet<String> {
                out.lines()
                    .filter_map(|line| line.strip_prefix(verb))
                    .map(|path| {
                        path.strip_prefix(&format!("{dir}/"))
                            .unwrap_or(path)
                            .to_owned()
                    })
                    .collect()
            };
            let owned = |labels: &[&str]| -> BTreeSet<String> {
                let paths = labels.iter().flat_map(|label| shown(label));
                paths.map(str::to_owned).collect()
            };
            assert_eq!(
                owned(&["Create", "Change"]),
                below("wrote "),
                "{case}: {err}"
            );
            assert_eq!(owned(&["Delete"]), below("removed "), "{case}");
        }
    }
}

#[test]
fn a_flag_answers_its_question() {
    for (words, questions) in [
        (&["init"][..], 3),
        (&["init", "--agents=codex"], 2),
        (&["init", "--ci=none"], 2),
        (&["init", "--no-generate"], 2),
        (&["init", "--agents=codex", "--ci=none", "--no-generate"], 0),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-init-ask-flag-");
        let asked = ask(words, scratch.path(), &enters_then_yes(questions));
        assert!(asked.chosen().applies());
        assert_eq!(asked.screen.unread(), 0, "{words:?}");
    }
}

#[test]
fn existing_files_preselect_their_choice() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-found-");
    let root = scratch.path();
    fs::write(root.join("CLAUDE.md"), "# Notes\n").expect("claude");
    fs::write(root.join(".gitlab-ci.yml"), "stages: []\n").expect("gitlab");
    fs::write(root.join("MODULE.bazel"), "module(name = \"app\")\n").expect("module");
    let asked = ask(&["init"], root, &enters_then_yes(3));
    assert_eq!(asked.chosen().agents, [Agent::Claude]);
    assert_eq!(asked.chosen().ci, Some(Ci::Gitlab));
}

#[test]
fn cancelling_any_question_writes_nothing_and_exits_130() {
    for answered in 0..4 {
        for cancel in [Some(Key::CtrlC), Some(Key::Escape), None] {
            let scratch = dx_test_scratch::tempdir("dx-init-ask-cancel-");
            let mut keys = enters(answered);
            keys.extend(cancel.clone());
            let asked = ask(&["init"], scratch.path(), &keys);
            assert_eq!(asked.exit(), 130i32, "{answered} {cancel:?}");
            assert_eq!(asked.err, "dx: cancelled: stopped by signal 2\n");
            assert!(asked.screen.cursor_shown);
            assert!(is_empty(scratch.path()), "{answered} {cancel:?}");
        }
    }
}

#[test]
fn no_at_the_end_writes_nothing() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-no-");
    let keys = [enters(3), typed("no")].concat();
    let asked = ask(&["init"], scratch.path(), &keys);
    assert_eq!(asked.exit(), 1i32);
    assert!(is_empty(scratch.path()));
}

#[test]
fn writing_needs_a_yes_typed_after_the_summary() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-early-");
    let early = [typed("no"), typed("y")].concat();
    for last in [vec![early.clone()], vec![early, enters(3)]] {
        let mut keys = vec![enters(1), enters(1)];
        keys.extend(last);
        let asked = ask_with(HOST, &["init"], scratch.path(), Script::at_once(keys));
        assert_eq!(asked.exit(), 130i32);
        assert!(asked.screen.shown.contains("Write these files?"));
        assert!(is_empty(scratch.path()));
    }
}

#[test]
fn a_license_is_accepted_only_by_an_explicit_yes() {
    let source = |name: &str| {
        let scratch = dx_test_scratch::tempdir(name);
        fs::write(scratch.path().join("main.cc"), "int main() {}\n").expect("source");
        scratch
    };
    let words = ["init", "--agents=claude", "--ci=none", "--no-generate"];
    let refused_tree = source("dx-init-ask-refused-");
    let refused = ask_on(LICENSED_HOST, &words, refused_tree.path(), &enters(9));
    assert_eq!(refused.exit(), 1i32);
    assert!(
        refused.err.contains("accept it with --accept-license"),
        "{}",
        refused.err
    );
    assert!(!refused_tree.path().join("MODULE.bazel").exists());

    let tree = source("dx-init-ask-accepted-");
    let keys = [enters(1), vec![typed("y"); 9].concat()].concat();
    let accepted = ask_on(LICENSED_HOST, &words, tree.path(), &keys);
    let ids = &accepted.chosen().accept_license;
    assert_ne!(ids, &Vec::<String>::new());
    for id in ids {
        let terms = dx_adopt::licenses::terms_url(id).expect("terms");
        assert!(accepted.screen.shown.contains(terms), "{id}");
        assert!(
            accepted
                .screen
                .shown
                .contains(&format!("--accept-license={id}"))
        );
    }
    let (code, _out, err) = run(accepted.chosen(), tree.path());
    assert_eq!(code, 0i32, "{err}");
    let module = fs::read_to_string(tree.path().join("MODULE.bazel")).expect("module");
    for id in ids {
        assert!(module.contains(id.as_str()), "{module}");
    }

    let mut given: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    given.extend(ids.iter().map(|id| format!("--accept-license={id}")));
    let given_words: Vec<&str> = given.iter().map(String::as_str).collect();
    let given_tree = source("dx-init-ask-given-");
    let answered = ask_on(
        LICENSED_HOST,
        &given_words,
        given_tree.path(),
        &enters_then_yes(1),
    );
    assert_eq!(&answered.chosen().accept_license, ids);
}

#[test]
fn a_current_tree_is_checked_without_a_question() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-current-");
    let root = scratch.path();
    adopt(root);
    for absent in [false, true] {
        if absent {
            fs::remove_file(root.join("AGENTS.md")).expect("remove");
        }
        let asked = ask(&["init"], root, &[]);
        assert!(!asked.chosen().applies());
        assert_eq!(asked.screen.shown, "");
        assert_eq!(asked.screen.reads, 0);
        let (code, out, _err) = run(asked.chosen(), root);
        assert_eq!(code, 0i32);
        assert_eq!(out.contains("init current: "), !absent, "{out}");
    }
}

#[test]
fn a_directory_with_files_asks_where_to_go() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-dir-");
    let root = scratch.path();
    fs::write(root.join("notes.txt"), "mine\n").expect("notes");
    let keys = [typed("../out"), typed("demo"), enters_then_yes(3)].concat();
    let asked = ask(&["init"], root, &keys);
    assert_eq!(asked.chosen().targets, ["demo"]);
    let (code, _out, err) = run(asked.chosen(), root);
    assert_eq!(code, 0i32, "{err}");
    assert!(root.join("demo/MODULE.bazel").is_file());
    assert!(!root.join("MODULE.bazel").exists());

    let here = ask(&["init"], root, &enters_then_yes(4));
    assert_eq!(here.chosen().targets, Vec::<String>::new());
    let given = ask(&["init", "other"], root, &enters_then_yes(3));
    assert_eq!(given.chosen().targets, ["other"]);
}

#[test]
fn a_problem_that_stops_apply_is_reported_before_a_question() {
    let blocked = dx_test_scratch::tempdir("dx-init-ask-blocked-");
    fs::write(blocked.path().join(".vscode"), "file\n").expect("file");
    fs::write(
        blocked.path().join("MODULE.bazel"),
        "module(name = \"app\")\n",
    )
    .expect("module");
    let ahead = dx_test_scratch::tempdir("dx-init-ask-ahead-");
    fs::write(
        ahead.path().join("MODULE.bazel"),
        "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
    )
    .expect("module");
    for (words, root, code) in [
        (&["init"][..], blocked.path(), 1i32),
        (&["init"], ahead.path(), 1i32),
        (&["init", "../out"], blocked.path(), 2i32),
        (&["init", "--accept-license=nope"], blocked.path(), 2i32),
    ] {
        let asked = ask(words, root, &enters(9));
        assert_eq!(asked.exit(), code, "{words:?}: {}", asked.err);
        assert_eq!(asked.screen.reads, 0, "{words:?}");
        assert_ne!(asked.err, "");
    }
}

#[test]
fn the_finished_screen_reads_as_questions_and_answers() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-screen-");
    let root = scratch.path();
    adopt(root);
    fs::remove_file(root.join("REPO.bazel")).expect("remove");
    fs::write(root.join("AGENTS.md"), "# Mine\n").expect("agents");
    let keys = [Key::Char(' '), Key::ArrowDown, Key::Char(' ')];
    let asked = ask(&["init"], root, &[&keys[..], &enters_then_yes(3)].concat());
    assert!(asked.chosen().applies());
    assert_eq!(
        asked.screen.shown,
        "\
Which agent tools do you use?
  claude, codex
Which CI provider do you use?
  github
Run `dx generate --apply` after init? [Y/n]
  yes

Create 8 files:
  (root)
    CLAUDE.md
    REPO.bazel
  .claude
    .claude/settings.json
  .codex
    .codex/hooks.json
  third_party
    third_party/rules_dx/.gitattributes
    third_party/rules_dx/BUILD.bazel
    third_party/rules_dx/foo.fix.patch
    third_party/rules_dx/rules_dx.MODULE.bazel

Change 2 files:
  (root)
    AGENTS.md
    MODULE.bazel

Then `dx generate --apply` writes its own files and may change these again.

The same without questions:
  dx init --apply --ci=github --agents=claude,codex

Write these files? [y/n]
  yes
"
    );
}
