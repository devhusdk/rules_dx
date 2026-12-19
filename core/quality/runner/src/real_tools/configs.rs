use super::super::real_fixtures::*;
use super::super::*;
use quality_commands::exec::MirrorContents;

fn gplint_tool() -> RealTool {
    bound_tool("cfg/gplint.json", br#"{"no-unnamed-features": "error"}"#)
}

#[test]
fn gplint_reports_findings_with_the_bound_config_and_never_fixes() {
    let backend = backend_for("gplint", gplint_tool(), roundtrip_gplint);
    let findings = backend
        .diagnose(
            "gplint",
            "lint",
            &single(
                "features/a.feature",
                "Feature:\n  Scenario: s\n    Given x\n",
            ),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "gplint");
    assert_eq!(findings[0].rule_id, "no-unnamed-features");
    assert_eq!(findings[0].path, "features/a.feature");
    assert_eq!(
        backend
            .diagnose(
                "gplint",
                "lint",
                &single("features/a.feature", "Feature: a\n  Scenario: s\n")
            )
            .expect("diagnosed"),
        []
    );
    let dirty = "Feature:\n  Scenario: s\n    Given x\n";
    assert_eq!(
        backend
            .apply_fix("gplint", "features/a.feature", dirty, "lint")
            .expect("check-only"),
        dirty
    );
}

#[test]
fn gplint_consumer_config_replaces_the_defaults() {
    let tool = RealTool {
        config_rel: Some("cfg/gplint.json".to_owned()),
        tool_files: vec![("cfg/gplint.json".to_owned(), b"{}".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("gplint", tool, roundtrip_gplint);
    assert_eq!(
        backend
            .diagnose(
                "gplint",
                "lint",
                &single("features/a.feature", "Feature:\n  Scenario: s\n")
            )
            .expect("diagnosed"),
        []
    );
}

fn selene_mirrors(tool: &RealTool, staged: &[MirrorFile]) -> Vec<String> {
    RealBackend::mirror_tool_files("selene", tool, staged, Path::new("/s"))
        .iter()
        .map(|mirror| mirror.mirror_rel.to_string_lossy().into_owned())
        .collect()
}

fn staged_file(rel: &str) -> MirrorFile {
    MirrorFile {
        mirror_rel: PathBuf::from(rel),
        contents: MirrorContents::Bytes(Vec::new()),
    }
}

fn shfmt_editorconfig_bytes(tool: &RealTool) -> Vec<u8> {
    root_editorconfig_bytes("shfmt", tool, &[])
}

fn root_editorconfig_bytes(tool_id: &str, tool: &RealTool, staged: &[MirrorFile]) -> Vec<u8> {
    let mirrors = RealBackend::mirror_tool_files(tool_id, tool, staged, Path::new("/s"));
    let found: Vec<_> = mirrors
        .iter()
        .filter(|mirror| mirror.mirror_rel == Path::new(".editorconfig"))
        .collect();
    assert_eq!(found.len(), 1, "one .editorconfig");
    match found[0].contents {
        MirrorContents::Bytes(ref bytes) => bytes.clone(),
        MirrorContents::Link(_) => panic!("bytes"),
    }
}

#[test]
fn fantomas_gets_a_root_editorconfig_with_lf_newlines() {
    assert_eq!(
        root_editorconfig_bytes("fantomas", &plain_tool(), &[]),
        b"root = true\n\n[*.{fs,fsi,fsx}]\nend_of_line = lf\n"
    );
    let mirrors = RealBackend::mirror_tool_files(
        "fantomas",
        &plain_tool(),
        &[staged_file(".editorconfig")],
        Path::new("/s"),
    );
    assert!(
        mirrors
            .iter()
            .all(|mirror| mirror.mirror_rel != Path::new(".editorconfig"))
    );
}

#[test]
fn shfmt_gets_the_bound_config_as_its_only_root_editorconfig() {
    let bound = RealTool {
        config_rel: Some("core/quality/configs/shfmt/config.editorconfig".to_owned()),
        tool_files: vec![(
            "core/quality/configs/shfmt/config.editorconfig".to_owned(),
            b"[*]\nindent_style = tab\n".to_vec(),
        )],
        ..plain_tool()
    };
    assert_eq!(
        shfmt_editorconfig_bytes(&bound),
        b"root = true\n\n[*]\nsimplify = true\n[*]\nindent_style = tab\n"
    );
    let user = RealTool {
        config_rel: Some(".editorconfig".to_owned()),
        tool_files: vec![(
            ".editorconfig".to_owned(),
            b"[*]\nindent_size = 2\n".to_vec(),
        )],
        ..plain_tool()
    };
    assert_eq!(
        shfmt_editorconfig_bytes(&user),
        b"root = true\n\n[*]\nsimplify = true\n[*]\nindent_size = 2\n"
    );
    assert_eq!(
        shfmt_editorconfig_bytes(&plain_tool()),
        b"root = true\n\n[*]\nsimplify = true\n"
    );
}

fn shipped_std() -> (String, Vec<u8>) {
    (staging::SELENE_STD_STAGED.to_owned(), b"std".to_vec())
}

#[test]
fn selene_user_config_gets_the_std_at_the_root() {
    let tool = RealTool {
        config_rel: Some("cfg/selene.toml".to_owned()),
        tool_files: vec![
            (
                "cfg/selene.toml".to_owned(),
                b"std = \"lua53+lua54\"".to_vec(),
            ),
            shipped_std(),
        ],
        ..plain_tool()
    };
    assert_eq!(selene_mirrors(&tool, &[]), ["cfg/selene.toml", "lua54.yml"]);
}

#[test]
fn selene_user_shipped_std_is_not_shadowed() {
    for shipped in ["lua54.yaml", "cfg/lua54.yml", "lua54.toml"] {
        let tool = RealTool {
            config_rel: Some("cfg/selene.toml".to_owned()),
            tool_files: vec![
                ("cfg/selene.toml".to_owned(), Vec::new()),
                (shipped.to_owned(), Vec::new()),
                shipped_std(),
            ],
            ..plain_tool()
        };
        assert_eq!(
            selene_mirrors(&tool, &[]),
            ["cfg/selene.toml", shipped],
            "{shipped}"
        );
        let bare = RealTool {
            config_rel: Some("cfg/selene.toml".to_owned()),
            tool_files: vec![shipped_std()],
            ..plain_tool()
        };
        assert!(
            selene_mirrors(&bare, &[staged_file(shipped)]).is_empty(),
            "{shipped}"
        );
    }
}

#[test]
fn tools_without_a_bound_config_never_get_a_runner_default() {
    for &tool_id in staging::BASE_TOOLS {
        let backend = backend_for(tool_id, plain_tool(), missing_spawn);
        let empty = BTreeMap::new();
        let staged = backend
            .stage_scratch(tool_id, &plain_tool(), &empty, &empty, &empty)
            .expect("scratch");
        let err = RealBackend::config_abs(tool_id, &plain_tool(), &staged.scratch)
            .expect_err("no config");
        assert!(
            err.to_string().contains("no bound config"),
            "{tool_id}: {err}"
        );
    }
}

#[test]
fn every_runner_base_tool_binds_its_base_config() {
    let unbound: Vec<&str> = staging::BASE_TOOLS
        .iter()
        .copied()
        .filter(|&tool_id| {
            !dx_tool_configs::TOOL_CONFIGS
                .iter()
                .any(|config| config.id == tool_id && config.binds_base)
        })
        .collect();
    assert!(
        unbound.is_empty(),
        "the runner stages a base config for tools whose tool config does not set binds_base: {unbound:?}"
    );
}

#[test]
fn selene_embedded_std_is_the_merged_file() {
    let std = core::str::from_utf8(include_bytes!(
        "../../../../../lua/private/quality/lua54.yml"
    ))
    .expect("utf8");
    assert!(!std.lines().any(|line| line.starts_with("base:")));
    assert!(std.contains("lua54"));
}

#[test]
fn pmd_shipped_config_covers_unused_code() {
    let text =
        core::str::from_utf8(include_bytes!("../../../configs/pmd/config.xml")).expect("utf8");
    for rule in [
        "UnusedPrivateMethod",
        "UnusedPrivateField",
        "UnusedLocalVariable",
        "UnusedFormalParameter",
        "UnusedAssignment",
    ] {
        assert!(
            text.contains(&format!("bestpractices.xml/{rule}\"")),
            "{rule}"
        );
    }
}

#[test]
fn gplint_crashes_are_never_clean() {
    let backend = backend_for("gplint", gplint_tool(), roundtrip_gplint);
    let err = backend
        .diagnose("gplint", "lint", &single("features/a.feature", "BROKEN\n"))
        .expect_err("empty stdout fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    assert!(err.to_string().contains("Error running gplint"), "{err}");
}
