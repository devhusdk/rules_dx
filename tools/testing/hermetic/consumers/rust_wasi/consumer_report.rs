#[cfg(not(consumer_toolchain))]
compile_error!(
    "consumer_report needs --cfg=consumer_toolchain from the consumer rust.toolchain extra_rustc_flags"
);

use shared_tasks::{Board, CORE_VERSION, reply};

const BOARD: &str = "[x] Pin the Rust toolchain\n[ ] Override the toolchain\n";

fn main() -> Result<(), String> {
    let mut board =
        Board::load(BOARD).map_err(|err| format!("the fixed board parses: {err:?}"))?;
    println!("{}", reply(&mut board, "done 2"));
    println!("summary {}", board.summary());
    println!("core={CORE_VERSION} toolchain=consumer");
    Ok(())
}
