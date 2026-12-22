use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use std::path::PathBuf;

use dx_plan::args::{self, Invocation};
use dx_testing::cli;
use dx_worktree::host::Server;
use dx_worktree::ops::{Added, Capacity, Warning};

pub(super) fn with<T>(mut value: T, init: impl FnOnce(&mut T)) -> T {
    init(&mut value);
    value
}

pub(super) fn built<T>(init: impl FnOnce(&mut T)) -> T
where
    T: Default,
{
    with(T::default(), init)
}

pub(super) fn parsed(words: &[&str]) -> Invocation {
    args::parse(&cli::strings(words)).expect("parse")
}

pub(super) fn capacity() -> Capacity {
    Capacity::new(
        Some(40 << 30i32),
        Some(12 << 30i32),
        Some(30 << 30i32),
        vec![Server::new(
            9,
            1024,
            Some(PathBuf::from("/path")),
            None,
            None,
        )],
    )
}

pub(super) fn added() -> Added {
    Added::new(
        Some("origin/main".to_owned()),
        PathBuf::from("/cache/slots/3"),
        false,
        3,
        vec![Warning::new(
            NoticeCode::Error(ErrorCode::FetchFailed),
            "cannot fetch origin, using local refs: offline".to_owned(),
        )],
    )
}
