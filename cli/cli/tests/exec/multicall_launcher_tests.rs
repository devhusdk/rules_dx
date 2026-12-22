use dx_testing::CommandExt as _;
use std::path::Path;
use std::process::Command;

const UNKNOWN_FLAG: &str = "--dx-unknown-flag";
const UNIX_ONLY: [&str; 2] = ["apple_ops", "appimage_packer"];
const OTHER_SIGNATURES: [(&str, &str); 22] = [
    ("ansible_lock", "ansible.lock.json: "),
    ("api_spec_preflight", "openapi codegen preflight: "),
    ("appimage_packer", "dx_appimage: "),
    ("bicep_lock", "bicep.lock.json: "),
    ("buf_diff", "usage: diff -u "),
    ("d_lock", "dub.lock.json: "),
    ("elixir_lock", "hex.lock.json: "),
    ("fortran_lock", "fpm.lock.json: "),
    ("lua_lock", "luarocks.lock.json: "),
    ("npm_packer", "usage: npm_pack "),
    ("ocaml_dune", "ocaml_cc_driver: unknown mode "),
    ("ocaml_lock", "opam.lock.json: "),
    ("perl_lock", "cpan.lock.json: "),
    ("php_lock", "composer.lock.json: "),
    ("powershell_lock", "powershell.lock.json: "),
    ("ruby_lock", "ruby.lock.json: "),
    ("symbols_dsym", "dsym: "),
    ("symbols_pdb", "pdb: "),
    ("symbols_split", "split: "),
    ("terraform_lock", "terraform.lock.json: "),
    ("tool_resolve", "Usage: dx tool_resolve "),
    ("zig_lock", "zig.lock.json: "),
];

fn assert_refused_by(name: &str, signature: Option<&str>, dir: &Path, command: &mut Command) {
    let output = command
        .current_dir(dir)
        .env_remove("COVERAGE_DIR")
        .env_remove("TARGET_AR")
        .run_output()
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    let err = String::from_utf8_lossy(&output.stderr);
    let signed = signature.map_or_else(
        || err.contains(&format!("{name}: ")) || err.contains(&format!("usage: {name} ")),
        |text| err.contains(text),
    );
    assert!(
        signed && !output.status.success(),
        "{name}: another tool answered ({}):\n{err}",
        output.status
    );
}

#[test]
fn every_subcommand_runs_its_own_tool() {
    let scratch = dx_test_scratch::tempdir("dx-multicall-subcommands-");
    let dx = dx_testing::dx_binary();
    let hub = dx_testing::read(&dx_testing::env_rlocation("DX_HUB_TARGETS"));
    let names: Vec<&str> = hub
        .lines()
        .filter(|name| !name.is_empty())
        .filter(|name| cfg!(unix) || !UNIX_ONLY.contains(name))
        .chain(["tool_resolve"])
        .collect();
    assert!(names.len() > OTHER_SIGNATURES.len(), "{names:?}");
    for name in names {
        let args: &[&str] = if name == "release_tree" {
            &[".", UNKNOWN_FLAG]
        } else {
            &[UNKNOWN_FLAG]
        };
        let signature = OTHER_SIGNATURES
            .iter()
            .find(|(other, _)| *other == name)
            .map(|&(_, text)| text);
        assert_refused_by(
            name,
            signature,
            scratch.path(),
            Command::new(&dx).arg(name).args(args),
        );
    }
}

#[cfg(unix)]
#[test]
fn every_program_name_runs_its_own_tool() {
    use std::os::unix::process::CommandExt as _;

    let scratch = dx_test_scratch::tempdir("dx-multicall-names-");
    let dx = dx_testing::dx_binary();
    for (name, signature) in [
        ("codegen_shard_writer", None),
        ("collect_native", Some("dx coverage collector: ")),
        ("conda-ocaml-cc", Some("ocaml_cc_driver: conda-ocaml-cc: ")),
        ("deploy_tool", None),
        (
            "dx-ocaml-compile",
            Some("ocaml_cc_driver: dx-ocaml-compile: "),
        ),
        ("env_shard_writer", None),
        ("file", Some("dx_appimage: ")),
        ("ghc", Some("ghc_musl: ")),
        ("lsp_check", None),
        ("msvc_lib", None),
        ("quality_exec", None),
        ("quality_markdown", None),
        ("quality_notebook", None),
        ("quality_parse", None),
        ("quality_plan", None),
        ("quality_runner", None),
        ("quality_xml", None),
    ] {
        assert_refused_by(
            name,
            signature,
            scratch.path(),
            Command::new(&dx).arg0(name).arg(UNKNOWN_FLAG),
        );
    }
}
