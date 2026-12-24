use super::{Questions, asks};
use crate::prompt::Prompt;
use crate::prompt::tests::Script;
use crate::test_support::{adopt, invocation, run, run_shipped};
use alloc::collections::BTreeSet;
use console::Key;
use dx_plan::args::{Agent, Ci, Invocation};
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

    fn created(&self) -> BTreeSet<&str> {
        self.screen
            .shown
            .split("\nCreate ")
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
    let mut screen = Script::new(keys);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let chosen = Questions {
        err: &mut err,
        out: &mut out,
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
    let keys = [
        Key::Char(' '),
        Key::Enter,
        Key::ArrowDown,
        Key::Enter,
        Key::Char('n'),
        Key::Char('y'),
    ];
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
    let (flag_code, flag_out, flag_err) = run_shipped(&invocation(&words), flags.path());
    let (code, out, err) = run_shipped(chosen, root);
    assert_eq!((code, flag_code), (0i32, 0i32), "{err}{flag_err}");
    assert_eq!(out, flag_out);
    assert!(root.join(".claude/settings.json").is_file());
    assert!(root.join(".gitlab-ci.yml").is_file());
    assert!(!root.join(".github/workflows/ci.yml").exists());
    let patches = asked
        .screen
        .shown
        .lines()
        .find_map(|line| line.strip_prefix("Also writes the rules_dx patches in "))
        .and_then(|line| line.strip_suffix('.'))
        .expect("patch directory");
    let (under_patches, wrote): (BTreeSet<&str>, BTreeSet<&str>) = out
        .lines()
        .filter_map(|line| line.strip_prefix("wrote "))
        .partition(|path| Path::new(path).starts_with(patches));
    assert_ne!(under_patches, BTreeSet::new());
    assert_eq!(asked.created(), wrote);
}

#[test]
fn a_flag_answers_its_question() {
    for (words, questions) in [
        (&["init"][..], 4),
        (&["init", "--agents=codex"], 3),
        (&["init", "--ci=none"], 3),
        (&["init", "--no-generate"], 3),
        (&["init", "--agents=codex", "--ci=none", "--no-generate"], 1),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-init-ask-flag-");
        let asked = ask(words, scratch.path(), &enters(9));
        assert!(asked.chosen().applies());
        assert_eq!(asked.screen.reads, questions, "{words:?}");
    }
}

#[test]
fn existing_files_preselect_their_choice() {
    let scratch = dx_test_scratch::tempdir("dx-init-ask-found-");
    let root = scratch.path();
    fs::write(root.join("CLAUDE.md"), "# Notes\n").expect("claude");
    fs::write(root.join(".gitlab-ci.yml"), "stages: []\n").expect("gitlab");
    fs::write(root.join("MODULE.bazel"), "module(name = \"app\")\n").expect("module");
    let asked = ask(&["init"], root, &enters(4));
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
    let mut keys = enters(3);
    keys.push(Key::Char('n'));
    let asked = ask(&["init"], scratch.path(), &keys);
    assert_eq!(asked.exit(), 1i32);
    assert!(is_empty(scratch.path()));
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
    let mut keys = vec![Key::Enter];
    keys.extend(vec![Key::Char('y'); 9]);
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
    let answered = ask_on(LICENSED_HOST, &given_words, given_tree.path(), &enters(2));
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
    let mut keys: Vec<Key> = "../out".chars().map(Key::Char).collect();
    keys.push(Key::Enter);
    keys.extend("demo".chars().map(Key::Char));
    keys.extend(enters(5));
    let asked = ask(&["init"], root, &keys);
    assert_eq!(asked.chosen().targets, ["demo"]);
    let (code, _out, err) = run(asked.chosen(), root);
    assert_eq!(code, 0i32, "{err}");
    assert!(root.join("demo/MODULE.bazel").is_file());
    assert!(!root.join("MODULE.bazel").exists());

    let here = ask(&["init"], root, &enters(5));
    assert_eq!(here.chosen().targets, Vec::<String>::new());
    let given = ask(&["init", "other"], root, &enters(4));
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
    let keys = [
        Key::Char(' '),
        Key::ArrowDown,
        Key::Char(' '),
        Key::Enter,
        Key::Enter,
        Key::Enter,
        Key::Enter,
    ];
    let asked = ask(&["init"], root, &keys);
    assert!(asked.chosen().applies());
    assert_eq!(
        asked.screen.shown,
        "\
Which agent tools do you use?
  claude, codex
Which CI provider do you use?
  github
Run `dx generate --apply` after init? [Y/n] yes

Create 4 files:
  (root)
    CLAUDE.md
    REPO.bazel
  .claude
    .claude/settings.json
  .codex
    .codex/hooks.json

Change 1 file:
  (root)
    AGENTS.md

Then `dx generate --apply` writes its files, and the rules_dx patches in third_party/rules_dx.

The same without questions:
  dx init --apply --ci=github --agents=claude,codex

Write these files? [Y/n] yes
"
    );
}
