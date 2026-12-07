//! Native entry point for the web consumer fixture.

use std::io::{self, Write as _};
use wasm_bindgen as _;

fn main() {
    let _ignored: io::Result<()> = writeln!(io::stdout(), "{}", consumer_web::greeting("native"));
}
