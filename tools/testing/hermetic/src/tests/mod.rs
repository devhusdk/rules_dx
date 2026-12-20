mod coverage;
mod evidence;
mod isolation;
mod manifest;
mod paths;
mod probes;
mod qualify;
mod session;
mod startup;
mod workspace;

use crate::constants::{REQUIRED_PROBES, SCHEMA};
use crate::evidence::verify_evidence;
use crate::isolation::Isolation;
use crate::manifest::{Manifest, parse_manifest};
use crate::probes::{leak_cmd_attr, leak_targets, leaks_build_host, probe_expectation};
use crate::session::Session;
use dx_digest::sha256_hex;
use dx_module_bazel::ModuleFile;
use dx_path::host::Os;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::{env, fs};

const CPP_RUST_LANGUAGES: &[&str] = &["cpp", "rust"];

fn manifest_for(label: &str, languages: &[&str]) -> Manifest {
    Manifest {
        label: label.to_owned(),
        languages: languages
            .iter()
            .map(|language| (*language).to_owned())
            .collect(),
        module: "m".to_owned(),
        repo_name: "r".to_owned(),
        workspace_dir: "ws".to_owned(),
        patterns: vec!["//...".to_owned()],
        failures: Vec::new(),
        fetch_fails: false,
        coverage: Vec::new(),
        covered: Vec::new(),
        generate: false,
        files: Vec::new(),
        module_fragment: Some(PathBuf::from("f")),
        compiler: None,
        platform: String::new(),
        lint_findings: Vec::new(),
        dx: PathBuf::from("d"),
        module_file: PathBuf::from("MODULE.bazel"),
        bazelversion: PathBuf::from(".bazelversion"),
    }
}

fn cpp_rust() -> Manifest {
    manifest_for("//tools/testing/hermetic:cpp_rust", CPP_RUST_LANGUAGES)
}

fn probe_record(name: &str, expect: &str, marker: &str, network: &str, argv: &[&str]) -> Value {
    json!({
        "name": name,
        "verdict": "ok",
        "expect": expect,
        "marker": marker,
        "network": network,
        "argv": argv,
    })
}

fn good_evidence() -> Value {
    let probes: Vec<Value> = REQUIRED_PROBES
        .iter()
        .map(|name| {
            let (expect, marker) = probe_expectation(name, Os::Linux);
            let network = if *name == "fetch" {
                "allowed"
            } else {
                "denied"
            };
            probe_record(name, expect, marker, network, &[])
        })
        .collect();
    json!({
        "schema": SCHEMA,
        "qualification": "//tools/testing/hermetic:cpp_rust",
        "languages": ["cpp", "rust"],
        "rules_dx": {"commit": "abc123", "dirty": false},
        "result": "qualified",
        "host": {"os": "linux", "arch": "x86_64", "kernel": "6.8.0"},
        "probes": probes,
        "artifacts": [
            {"path": "bazel-out/k8-fastbuild/bin/app", "sha256": sha256_hex(b"app"), "machine": "x86_64"},
            {"path": "bazel-out/k8-fastbuild/bin/libapp.a", "sha256": sha256_hex(b"lib"), "machine": null},
        ],
        "target": {"machines": ["x86_64"]},
    })
}

fn verify(evidence: &Value) -> Result<(), String> {
    verify_evidence(evidence, "abc123", &cpp_rust())
}

fn runfiles_manifest() -> Manifest {
    let rel = env::var("DX_HERMETIC_MANIFEST").expect("DX_HERMETIC_MANIFEST names the manifest");
    let text =
        fs::read_to_string(dx_testing::resolve_runfiles(&rel)).expect("manifest is readable");
    let mut value: Value = serde_json::from_str(&text).expect("manifest is JSON");
    value["dx"] = json!(env::var("DX_HERMETIC_DX").expect("DX_HERMETIC_DX names the dx"));
    let base = env::current_dir().expect("runfiles cwd");
    parse_manifest(&value.to_string(), &base).expect("manifest parses")
}

fn fixture_session() -> Session {
    Session {
        manifest: parse_manifest(
            &json!({
                "label": "//x:y",
                "languages": ["cpp"],
                "module": "m",
                "repo_name": "r",
                                "workspace_dir": "ws",
                "patterns": ["//..."],
                "failures": {},
                "coverage": [],
                "covered": [],
                "files": [],
                "module_fragment": "f",
                "dx": "d",
                "module_file": "MODULE.bazel",
                "bazelversion": ".bazelversion",
            })
            .to_string(),
            Path::new("/"),
        )
        .unwrap(),
        root: PathBuf::from("/q"),
        workspace: PathBuf::from("/q/consumer ws"),
        out: PathBuf::from("/out"),
        source: PathBuf::from("/src"),
        bazelisk: PathBuf::from("/q/bin/bazelisk"),
        bazel: PathBuf::from("/q/bin/bazelisk"),
        bazelisk_home: PathBuf::from("/q/bazelisk"),
        isolation: Isolation::default(),
        probes: Vec::new(),
        bash: Some(PathBuf::from("/msys/bash.exe")),
        applets: PathBuf::from("/q/applets"),
    }
}

type LeakFields = (String, String, Vec<String>);

fn rendered_leaks(os: Os, tool: &str) -> Vec<LeakFields> {
    let build = leaks_build_host(os, tool);
    ModuleFile::parse_build(&build)
        .expect("leak package BUILD parses")
        .calls()
        .iter()
        .map(|call| {
            let field = |key: &str| call.str(key).unwrap_or_default().to_owned();
            let tags = call.str_list("tags").into_iter().map(str::to_owned);
            (field("name"), field(leak_cmd_attr(os)), tags.collect())
        })
        .collect()
}

fn typed_leaks(os: Os, tool: &str) -> Vec<LeakFields> {
    leak_targets(os, tool)
        .into_iter()
        .map(|target| {
            let tags = target.tags.iter().copied().map(str::to_owned);
            (target.name.to_owned(), target.cmd, tags.collect())
        })
        .collect()
}

fn fake_elf() -> Vec<u8> {
    let mut head = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0];
    head.resize(18, 0);
    head.extend_from_slice(&[0x3e, 0x00]);
    head
}

fn probe_manifest_json() -> Value {
    json!({
        "label": "//x:y",
        "languages": ["java"],
        "module": "m",
        "repo_name": "r",
        "workspace_dir": "ws",
        "patterns": ["//..."],
        "failures": {
            "//app/cli:cli_indirect": "[strict] Using type billing.",
            "//app/lib:lib_without_gson": "package com.google.gson does not exist",
        },
        "coverage": ["//app/..."],
        "covered": ["app/lib/Lib.java"],
        "files": [{"src": "Lib.java", "dest": "app/lib/Lib.java"}],
        "module_fragment": "f",
        "dx": "d",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    })
}

fn probe_manifest() -> Manifest {
    parse_manifest(&probe_manifest_json().to_string(), Path::new("/")).unwrap()
}
