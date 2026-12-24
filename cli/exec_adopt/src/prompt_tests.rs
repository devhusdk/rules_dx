use super::{Prompt, Screen, is_cancel};
use alloc::collections::VecDeque;
use console::{Key, measure_text_width};
use std::io;
use std::io::ErrorKind;

pub(crate) struct Script {
    pub(crate) columns: usize,
    pub(crate) cursor_shown: bool,
    keys: VecDeque<VecDeque<Key>>,
    pub(crate) reads: usize,
    pub(crate) shown: String,
    typed: VecDeque<Key>,
    writes: Vec<String>,
}

impl Script {
    pub(crate) fn new(keys: &[Key]) -> Self {
        Self::at_once(keys.iter().map(|key| vec![key.clone()]))
    }

    pub(crate) fn at_once(keys: impl IntoIterator<Item = Vec<Key>>) -> Self {
        Self {
            columns: 80,
            cursor_shown: true,
            keys: keys.into_iter().map(VecDeque::from).collect(),
            reads: 0,
            shown: String::new(),
            typed: VecDeque::new(),
            writes: Vec::new(),
        }
    }

    pub(crate) fn unread(&self) -> usize {
        self.keys.iter().map(VecDeque::len).sum::<usize>() + self.typed.len()
    }
}

impl Screen for Script {
    fn columns(&self) -> usize {
        self.columns
    }

    fn discard_typed(&mut self) -> io::Result<()> {
        self.typed.clear();
        Ok(())
    }

    fn erase_line(&mut self) -> io::Result<()> {
        let start = self.shown.rfind('\n').map_or(0, |end| end + 1);
        self.shown.truncate(start);
        Ok(())
    }

    fn erase_lines_above(&mut self, count: usize) -> io::Result<()> {
        assert!(self.shown.ends_with('\n'), "{:?}", self.shown);
        for _ in 0..count {
            let _newline = self.shown.pop();
            self.erase_line()?;
        }
        Ok(())
    }

    fn read_key(&mut self) -> io::Result<Key> {
        self.reads += 1;
        if self.typed.is_empty() {
            self.typed = self.keys.pop_front().unwrap_or_default();
        }
        self.typed
            .pop_front()
            .ok_or_else(|| io::Error::from(ErrorKind::UnexpectedEof))
    }

    fn show_cursor(&mut self, shown: bool) -> io::Result<()> {
        self.cursor_shown = shown;
        Ok(())
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        self.shown.push_str(text);
        self.writes.push(text.to_owned());
        Ok(())
    }
}

pub(crate) fn typed(text: &str) -> Vec<Key> {
    text.chars().map(Key::Char).chain([Key::Enter]).collect()
}

#[test]
fn confirm_takes_a_typed_answer_or_the_default() {
    for (text, default, answer) in [
        ("y", Some(false), true),
        ("YES", None, true),
        ("n", Some(true), false),
        ("no", None, false),
        ("", Some(true), true),
        ("", Some(false), false),
    ] {
        let mut screen = Script::new(&typed(text));
        let got = Prompt::new(&mut screen, false).confirm("Go?", default);
        assert_eq!(got.expect("answer"), answer, "{text:?} {default:?}");
        assert_eq!(screen.unread(), 0);
        let shown = if answer { "\n  yes\n" } else { "\n  no\n" };
        assert!(screen.shown.ends_with(shown), "{:?}", screen.shown);
    }
}

#[test]
fn confirm_asks_again_until_the_answer_is_clear() {
    let keys = [typed(""), typed("nope"), typed("y")].concat();
    let mut screen = Script::new(&keys);
    let got = Prompt::new(&mut screen, false).confirm("Go?", None);
    assert!(got.expect("answer"));
    assert_eq!(
        screen.shown,
        "Go? [y/n]\n> \n  type y or n, then press Enter\n> nope\n  type y or n, then press Enter\n  yes\n"
    );
}

#[test]
fn keys_typed_before_a_question_never_answer_it() {
    type Asked = fn(&mut Prompt<'_>) -> io::Result<()>;
    let questions: [Asked; 4] = [
        |prompt| prompt.confirm("Q", Some(true)).map(drop),
        |prompt| prompt.choose_one("Q", &["a"], 0).map(drop),
        |prompt| prompt.choose_many("Q", &["a"], vec![true]).map(drop),
        |prompt| prompt.line("Q", ".", &|_| Ok(())).map(drop),
    ];
    for question in questions {
        let mut early = typed("no");
        early.extend(typed("y"));
        let mut screen = Script::at_once([early]);
        let mut prompt = Prompt::new(&mut screen, false);
        assert!(!prompt.confirm("First?", None).expect("answer"));
        let error = question(&mut prompt).expect_err("nothing was typed after the question");
        assert!(is_cancel(&error), "{error}");
    }
}

#[test]
fn choose_one_wraps_around_both_ends() {
    for (keys, picked) in [
        (vec![Key::Enter], 1),
        (vec![Key::ArrowDown, Key::Enter], 2),
        (vec![Key::ArrowDown, Key::ArrowDown, Key::Enter], 0),
        (vec![Key::ArrowUp, Key::ArrowUp, Key::Enter], 2),
        (vec![Key::Char(' '), Key::Enter], 1),
    ] {
        let mut screen = Script::new(&keys);
        let got = Prompt::new(&mut screen, false).choose_one("Which?", &["a", "b", "c"], 1);
        assert_eq!(got.expect("answer"), picked, "{keys:?}");
        assert!(screen.cursor_shown);
    }
}

#[test]
fn choose_many_toggles_the_row_under_the_pointer() {
    let keys = [Key::Char(' '), Key::ArrowDown, Key::Char(' '), Key::Enter];
    let mut screen = Script::new(&keys);
    let got = Prompt::new(&mut screen, false).choose_many(
        "Which?",
        &["a", "b", "c"],
        vec![true, false, true],
    );
    assert_eq!(got.expect("answer"), [false, true, true]);
    assert_eq!(screen.shown, "Which?\n  b, c\n");
}

#[test]
fn a_line_is_edited_checked_and_asked_again() {
    let mut keys = typed("bad");
    keys.push(Key::Char('x'));
    keys.extend([Key::Char('y'), Key::Backspace, Key::Enter]);
    let mut screen = Script::new(&keys);
    let check = |answer: &str| {
        if answer == "bad" {
            Err("not that".to_owned())
        } else {
            Ok(())
        }
    };
    let got = Prompt::new(&mut screen, false).line("Name?", ".", &check);
    assert_eq!(got.expect("answer"), "x");
    assert_eq!(
        screen.shown,
        "Name?\n(Enter keeps .)\n> bad\n  not that\n  x\n"
    );
    let mut kept = Script::new(&[Key::Enter]);
    let default = Prompt::new(&mut kept, false).line("Name?", ".", &check);
    assert_eq!(default.expect("answer"), ".");
}

#[test]
fn rows_never_reach_the_last_column_of_a_narrow_terminal() {
    let mut keys = typed("a/long/directory/name");
    keys.insert(0, Key::Enter);
    let mut screen = Script::new(&keys);
    screen.columns = 12;
    let mut prompt = Prompt::new(&mut screen, false);
    let picked = prompt.choose_one("Q", &["a label too long for the row", "b"], 0);
    assert_eq!(picked.expect("answer"), 0);
    let line = prompt.line("Q", ".", &|_| Ok(()));
    assert_eq!(line.expect("answer"), "a/long/directory/name");
    let rows: Vec<&String> = screen
        .writes
        .iter()
        .filter(|text| text.starts_with("> ") || text.starts_with("(arrows"))
        .collect();
    assert!(rows.len() > 20, "{rows:?}");
    for text in rows {
        assert!(measure_text_width(text.trim_end()) < 12, "{text:?}");
    }
}

#[test]
fn color_changes_only_the_styling() {
    let shown = |color: bool| {
        let mut screen = Script::new(&[Key::Enter]);
        let picked = Prompt::new(&mut screen, color).choose_one("Q", &["a"], 0);
        assert_eq!(picked.expect("answer"), 0);
        screen.shown
    };
    assert_ne!(shown(true), shown(false));
    assert_eq!(console::strip_ansi_codes(&shown(true)), shown(false));
}

#[test]
fn every_way_to_cancel_ends_the_question_and_shows_the_cursor() {
    for keys in [
        vec![Key::CtrlC],
        vec![Key::Escape],
        vec![Key::Char('\u{4}')],
        Vec::new(),
    ] {
        type Asked = fn(&mut Prompt<'_>) -> io::Result<()>;
        let questions: [Asked; 4] = [
            |prompt| prompt.confirm("Q", Some(true)).map(drop),
            |prompt| prompt.choose_one("Q", &["a"], 0).map(drop),
            |prompt| prompt.choose_many("Q", &["a"], vec![true]).map(drop),
            |prompt| prompt.line("Q", ".", &|_| Ok(())).map(drop),
        ];
        for question in questions {
            let mut screen = Script::new(&keys);
            let error = question(&mut Prompt::new(&mut screen, false)).expect_err("cancelled");
            assert!(is_cancel(&error), "{keys:?}: {error}");
            assert!(screen.cursor_shown, "{keys:?}");
            assert!(screen.shown.ends_with('\n'), "{keys:?}: {:?}", screen.shown);
        }
    }
}
