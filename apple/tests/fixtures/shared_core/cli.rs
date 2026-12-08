//! Prints the shared core version and the reply to one command.

use core::error::Error;
use std::io::{self, Write as _};

use shared_tasks::{Board, CORE_VERSION, reply};

fn main() -> Result<(), Box<dyn Error>> {
    let mut board = Board::load("")?;
    writeln!(
        io::stdout(),
        "core={CORE_VERSION} {}",
        reply(&mut board, "add check")
    )?;
    Ok(())
}
