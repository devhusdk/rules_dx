#[path = "../real/tests/common.rs"]
mod common;
#[path = "../real/tests/js.rs"]
mod js;
#[path = "../real/tests/keep_sorted.rs"]
mod keep_sorted;
#[path = "../real/tests/python.rs"]
mod python;
#[path = "../real/tests/shell.rs"]
mod shell;
#[path = "../real/tests/tombi.rs"]
mod tombi;
#[path = "../real/tests/tool_env/mod.rs"]
mod tool_env;

use super::real_core::*;
use super::real_fixtures::*;
use super::*;
use quality_result::encode_validated;

use common::*;
use shared::{file_args, ok_output, trimmed};

mod latex;
mod mbake;
mod nix;
mod notebook;
mod qml_buf;
mod redocly;
mod reporters;
mod rustfmt;
mod shared;
mod sqlfluff;
mod tflint;
mod trivy;
mod typecheck;
mod typst;
