use core::cell::{Cell, RefCell};
use core::fmt;
use std::collections::HashMap;
use std::io;
use std::rc::Rc;

use dx_apple_ops::util::{Cmd, Exit, Output, Runner};

pub type Handler = Box<dyn Fn(&Cmd) -> Output>;

pub struct Fake {
    pub calls: RefCell<Vec<Cmd>>,
    pub handler: Handler,
    pub stop: Rc<Cell<Option<i32>>>,
}

impl Fake {
    #[inline]
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.calls
            .borrow()
            .iter()
            .map(|cmd| cmd.args.join(" "))
            .collect()
    }

    #[inline]
    pub fn new(handler: impl Fn(&Cmd) -> Output + 'static) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            handler: Box::new(handler),
            stop: Rc::default(),
        }
    }
}

impl fmt::Debug for Fake {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fake")
            .field("calls", &self.calls)
            .finish_non_exhaustive()
    }
}

impl Runner for Fake {
    #[inline]
    fn capture(&self, cmd: &Cmd) -> Output {
        self.calls.borrow_mut().push(cmd.clone());
        (self.handler)(cmd)
    }

    #[inline]
    fn inherit(&self, cmd: &Cmd) -> io::Result<Exit> {
        self.calls.borrow_mut().push(cmd.clone());
        let out = (self.handler)(cmd);
        match out.code {
            Some(code) if code < 0 => Ok(Exit::Signal(-code)),
            Some(code) => Ok(Exit::Code(code)),
            None => Err(io::Error::other(out.stderr)),
        }
    }

    #[inline]
    fn stop_signal(&self) -> Option<i32> {
        self.stop.get()
    }
}

#[inline]
#[must_use]
pub fn ok(stdout: &str) -> Output {
    Output {
        code: Some(0),
        stderr: String::new(),
        stdout: stdout.to_owned(),
    }
}

#[inline]
#[must_use]
pub fn fail(code: i32, stderr: &str) -> Output {
    Output {
        code: Some(code),
        stderr: stderr.to_owned(),
        stdout: String::new(),
    }
}

#[inline]
#[must_use]
pub fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[inline]
pub fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|&(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    move |name| map.get(name).cloned().filter(|value| !value.is_empty())
}
