use console::{Key, Style, Term, measure_text_width, truncate_str};
use dx_os_sys::keyboard;
use dx_process_core::interrupted;
use std::io;
use std::io::{ErrorKind, IsTerminal as _};
#[cfg(unix)]
use std::os::fd::AsFd as _;

const END_OF_INPUT: char = '\u{4}';

type Reading<Answer> = Result<(Answer, String), String>;

pub(crate) trait Screen {
    fn columns(&self) -> usize;
    fn discard_typed(&mut self) -> io::Result<()>;
    fn erase_line(&mut self) -> io::Result<()>;
    fn erase_lines_above(&mut self, count: usize) -> io::Result<()>;
    fn read_key(&mut self) -> io::Result<Key>;
    fn show_cursor(&mut self, shown: bool) -> io::Result<()>;
    fn write(&mut self, text: &str) -> io::Result<()>;
}

impl Screen for Term {
    fn columns(&self) -> usize {
        usize::from(self.size().1)
    }

    fn discard_typed(&mut self) -> io::Result<()> {
        keyboard::discard_typed(io::stdin())
    }

    fn erase_line(&mut self) -> io::Result<()> {
        self.clear_line()
    }

    fn erase_lines_above(&mut self, count: usize) -> io::Result<()> {
        self.clear_last_lines(count)
    }

    // Why: between two reads the terminal turns Ctrl-C into a signal, which dx only records.
    fn read_key(&mut self) -> io::Result<Key> {
        #[cfg(unix)]
        let stdin = io::stdin();
        #[cfg(unix)]
        let _raw = keyboard::Raw::new(stdin.as_fd())?;
        #[cfg(unix)]
        dx_process_core::wait_for_input(&stdin)?;
        if interrupted().is_some() {
            return Ok(Key::CtrlC);
        }
        self.read_key_raw()
    }

    fn show_cursor(&mut self, shown: bool) -> io::Result<()> {
        if shown {
            Self::show_cursor(self)
        } else {
            self.hide_cursor()
        }
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        self.write_str(text)
    }
}

pub(crate) fn on_a_terminal() -> bool {
    keyboard::is_keyboard(io::stdin())
        && io::stdout().is_terminal()
        && io::stderr().is_terminal()
        && !console::is_dumb()
}

pub(crate) fn is_cancel(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::Interrupted | ErrorKind::UnexpectedEof
    )
}

fn row(label: &str, under_cursor: bool, mark: Option<bool>) -> String {
    let pointer = if under_cursor { '>' } else { ' ' };
    match mark {
        Some(true) => format!("{pointer} [x] {label}"),
        Some(false) => format!("{pointer} [ ] {label}"),
        None => format!("{pointer} {label}"),
    }
}

pub(crate) struct Prompt<'screen> {
    color: bool,
    screen: &'screen mut dyn Screen,
}

impl<'screen> Prompt<'screen> {
    pub(crate) fn new(screen: &'screen mut dyn Screen, color: bool) -> Self {
        Self { color, screen }
    }

    pub(crate) fn show(&mut self, text: &str) -> io::Result<()> {
        self.screen.write(text)
    }

    fn paint(&self, style: Style, text: &str) -> String {
        style.force_styling(self.color).apply_to(text).to_string()
    }

    fn key(&mut self) -> io::Result<Key> {
        match self.screen.read_key()? {
            Key::CtrlC | Key::Escape | Key::Char(END_OF_INPUT) => {
                Err(io::Error::from(ErrorKind::Interrupted))
            }
            key => Ok(key),
        }
    }

    pub(crate) fn confirm(&mut self, question: &str, default: Option<bool>) -> io::Result<bool> {
        let keys = match default {
            Some(true) => "[Y/n]",
            Some(false) => "[y/N]",
            None => "[y/n]",
        };
        let asked = format!("{} {keys}\n", self.paint(Style::new().bold(), question));
        self.typed(&asked, &|typed| {
            let answer = match typed.to_lowercase().as_str() {
                "" => default,
                "y" | "yes" => Some(true),
                "n" | "no" => Some(false),
                _ => None,
            };
            match answer {
                Some(true) => Ok((true, "yes".to_owned())),
                Some(false) => Ok((false, "no".to_owned())),
                None => Err("type y or n, then press Enter".to_owned()),
            }
        })
    }

    pub(crate) fn line(
        &mut self,
        question: &str,
        default: &str,
        check: &dyn Fn(&str) -> Result<(), String>,
    ) -> io::Result<String> {
        let bold = self.paint(Style::new().bold(), question);
        self.typed(&format!("{bold}\n(Enter keeps {default})\n"), &|typed| {
            let answer = if typed.is_empty() { default } else { typed };
            check(answer).map(|()| (answer.to_owned(), answer.to_owned()))
        })
    }

    fn typed<Answer>(
        &mut self,
        asked: &str,
        read: &dyn Fn(&str) -> Reading<Answer>,
    ) -> io::Result<Answer> {
        self.screen.discard_typed()?;
        self.screen.write(asked)?;
        loop {
            let row = self.typed_row()?;
            match read(row.trim()) {
                Ok((answer, shown)) => {
                    self.screen.erase_line()?;
                    self.screen.write(&format!("  {shown}\n"))?;
                    return Ok(answer);
                }
                Err(problem) => {
                    self.screen.discard_typed()?;
                    self.screen.write(&format!("\n  {problem}\n"))?;
                }
            }
        }
    }

    fn typed_row(&mut self) -> io::Result<String> {
        let mut typed = String::new();
        loop {
            let room = self.screen.columns().saturating_sub(4);
            let mut seen = typed.as_str();
            while measure_text_width(seen) > room {
                let mut rest = seen.chars();
                let _hidden = rest.next();
                seen = rest.as_str();
            }
            self.screen.erase_line()?;
            self.screen.write(&format!("> {seen}"))?;
            match self.key() {
                Ok(Key::Enter) => return Ok(typed),
                Ok(Key::Backspace) => drop(typed.pop()),
                Ok(Key::Char(letter)) if !letter.is_control() => typed.push(letter),
                Ok(_) => {}
                Err(error) => {
                    self.screen.write("\n")?;
                    return Err(error);
                }
            }
        }
    }

    pub(crate) fn choose_one(
        &mut self,
        question: &str,
        labels: &[&str],
        preselected: usize,
    ) -> io::Result<usize> {
        let mut cursor = preselected;
        self.pick(question, labels, &mut cursor, None)?;
        let answer = labels.get(cursor).copied().unwrap_or_default();
        self.screen.write(&format!("  {answer}\n"))?;
        Ok(cursor)
    }

    pub(crate) fn choose_many(
        &mut self,
        question: &str,
        labels: &[&str],
        mut chosen: Vec<bool>,
    ) -> io::Result<Vec<bool>> {
        self.pick(question, labels, &mut 0, Some(&mut chosen))?;
        let names: Vec<&str> = labels
            .iter()
            .zip(&chosen)
            .filter(|&(_, &marked)| marked)
            .map(|(label, _)| *label)
            .collect();
        let answer = if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        };
        self.screen.write(&format!("  {answer}\n"))?;
        Ok(chosen)
    }

    fn pick(
        &mut self,
        question: &str,
        labels: &[&str],
        cursor: &mut usize,
        marks: Option<&mut Vec<bool>>,
    ) -> io::Result<()> {
        let asked = self.paint(Style::new().bold(), question);
        self.screen.discard_typed()?;
        self.screen.write(&format!("{asked}\n"))?;
        self.screen.show_cursor(false)?;
        let picked = self.pick_rows(labels, cursor, marks);
        self.screen.show_cursor(true)?;
        picked
    }

    fn pick_rows(
        &mut self,
        labels: &[&str],
        cursor: &mut usize,
        mut marks: Option<&mut Vec<bool>>,
    ) -> io::Result<()> {
        let hint = if marks.is_some() {
            "(arrows move, space marks, Enter confirms)"
        } else {
            "(arrows move, Enter confirms)"
        };
        loop {
            // Why: a row that fills the last column can wrap, and then more rows need erasing than were written.
            let width = self.screen.columns().saturating_sub(1);
            for (index, label) in labels.iter().enumerate() {
                let marked = marks.as_ref().map(|marks| marks.get(index) == Some(&true));
                let text = row(label, index == *cursor, marked);
                let mut line = truncate_str(&text, width, "").into_owned();
                if index == *cursor {
                    line = self.paint(Style::new().cyan(), &line);
                }
                self.screen.write(&format!("{line}\n"))?;
            }
            self.screen
                .write(&format!("{}\n", truncate_str(hint, width, "")))?;
            let key = self.key();
            self.screen
                .erase_lines_above(labels.len().saturating_add(1))?;
            match key? {
                Key::Enter => return Ok(()),
                Key::ArrowUp => {
                    *cursor = cursor
                        .checked_sub(1)
                        .unwrap_or_else(|| labels.len().saturating_sub(1));
                }
                Key::ArrowDown => {
                    *cursor = cursor
                        .checked_add(1)
                        .filter(|next| *next < labels.len())
                        .unwrap_or(0);
                }
                Key::Char(' ') => {
                    if let Some(mark) = marks.as_mut().and_then(|marks| marks.get_mut(*cursor)) {
                        *mark = !*mark;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "prompt_tests.rs"]
pub(crate) mod tests;
