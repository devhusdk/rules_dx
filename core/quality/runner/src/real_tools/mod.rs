#[path = "../real/tests/common.rs"]
mod common;
#[path = "../real/tests/js.rs"]
mod js;
#[path = "../real/tests/keep_sorted.rs"]
mod keep_sorted;
#[path = "../real/tests/python.rs"]
mod python;
#[path = "../real/tests/replay.rs"]
mod replay;
#[path = "../real/tests/shell.rs"]
mod shell;
#[path = "../real/tests/tombi.rs"]
mod tombi;
#[path = "../real/tests/tool_env/mod.rs"]
mod tool_env;

use super::real_core::*;
use super::real_fixtures::*;
use super::*;
use crate::{full_selection, run_convergence, synthetic::per_path};
use quality_result::MAX_COMPLETED_ROUNDS;
use quality_result::encode_validated;
use quality_result::proto::Convergence;

use common::*;
use shared::{file_args, ok_output, trimmed};

mod ansible;
mod bicep;
mod cfn_lint;
mod checkmake;
mod cmakelint;
mod configs;
mod container_structure_test;
mod deadnix;
mod dialyzer;
mod elvis;
mod fix;
mod gersemi;
mod hadolint;
mod jvm_beam;
mod kubeconform;
mod latex;
mod linters;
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
mod unsafe_fixes;
