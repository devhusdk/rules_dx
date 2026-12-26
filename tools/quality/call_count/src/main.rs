extern crate alloc;

mod calls;
mod count;

use std::env;
use std::io::{self, Write as _};
use std::path::PathBuf;

use count::Generator;

const USAGE: &str = "usage: bazel run //tools/quality/call_count. It counts the calls in the BUILD files of the checkout, and how many of them no generator writes. Add `-- --json` for JSON.";

fn main() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let program = args.next().ok_or(USAGE)?;
    let (json, args): (Vec<_>, Vec<_>) = args.partition(|arg| arg == "--json");
    let checkout = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or(USAGE)?;
    let count = Generator {
        program: PathBuf::from(program),
        args,
    }
    .count(&checkout, &env::temp_dir())?;
    let text = if json.is_empty() {
        count.to_string()
    } else {
        format!("{}\n", count.to_json())
    };
    io::stdout()
        .write_all(text.as_bytes())
        .map_err(|error| format!("writing stdout: {error}"))
}
