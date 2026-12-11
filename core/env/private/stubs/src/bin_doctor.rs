use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(
        io::stdout(),
        "rules_dx managed environment tool: //core/env:doctor"
    )
}
