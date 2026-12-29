use super::*;

use std::path::PathBuf;

use codegen_shard::proto::{DxCodegenEntry, DxCodegenShard};
use dx_bep::CollectedArtifact;

fn entry(logical_path: &str, import_root: &str, namespace: &str) -> CodegenEntry {
    CodegenEntry {
        exec_path: String::new(),
        import_root: import_root.to_owned(),
        logical_path: logical_path.to_owned(),
        namespace: namespace.to_owned(),
        replaces: String::new(),
    }
}

fn entry_with_exec(
    logical_path: &str,
    import_root: &str,
    namespace: &str,
    exec_path: &str,
) -> CodegenEntry {
    CodegenEntry {
        exec_path: exec_path.to_owned(),
        import_root: import_root.to_owned(),
        logical_path: logical_path.to_owned(),
        namespace: namespace.to_owned(),
        replaces: String::new(),
    }
}

fn entry_with_replaces(
    logical_path: &str,
    import_root: &str,
    namespace: &str,
    exec_path: &str,
    replaces: &str,
) -> CodegenEntry {
    CodegenEntry {
        exec_path: exec_path.to_owned(),
        import_root: import_root.to_owned(),
        logical_path: logical_path.to_owned(),
        namespace: namespace.to_owned(),
        replaces: replaces.to_owned(),
    }
}

fn record(producer: &str, language: &str, entries: Vec<CodegenEntry>) -> CodegenRecord {
    CodegenRecord {
        entries,
        language: language.to_owned(),
        producer: producer.to_owned(),
    }
}

fn record_a() -> CodegenRecord {
    record(
        "//gen:alpha",
        "rust",
        vec![entry("src/alpha.rs", "src", "alpha")],
    )
}

fn record_b() -> CodegenRecord {
    record(
        "//gen:beta",
        "rust",
        vec![entry("src/beta.rs", "src", "beta")],
    )
}

fn shard_bytes(producer: &str, language: &str, entries: Vec<(&str, &str, &str, &str)>) -> Vec<u8> {
    shard_bytes_with_replaces(
        producer,
        language,
        entries
            .into_iter()
            .map(|(logical_path, import_root, namespace, exec_path)| {
                (logical_path, import_root, namespace, exec_path, "")
            })
            .collect(),
    )
}

fn shard_bytes_with_replaces(
    producer: &str,
    language: &str,
    entries: Vec<(&str, &str, &str, &str, &str)>,
) -> Vec<u8> {
    let shard = DxCodegenShard {
        producer: producer.to_owned(),
        language: language.to_owned(),
        entries: entries
            .into_iter()
            .map(
                |(logical_path, import_root, namespace, exec_path, replaces)| DxCodegenEntry {
                    logical_path: logical_path.to_owned(),
                    import_root: import_root.to_owned(),
                    namespace: namespace.to_owned(),
                    read_only: true,
                    exec_path: exec_path.to_owned(),
                    replaces: replaces.to_owned(),
                },
            )
            .collect(),
    };
    codegen_shard::encode_validated(&shard).expect("valid shard")
}

fn output(label: &str, files: Vec<(&str, Vec<u8>)>) -> TargetOutput {
    TargetOutput {
        label: label.to_owned(),
        aspect: None,
        configuration: None,
        success: true,
        declared: true,
        incomplete: false,
        artifacts: files
            .into_iter()
            .map(|(path, bytes)| CollectedArtifact {
                exec_path: PathBuf::from(path),
                bytes,
            })
            .collect(),
    }
}

fn collect_records(outputs: &[TargetOutput]) -> Result<Vec<CodegenRecord>, CollectError> {
    collect_plan(outputs).map(|plan| plan.records)
}

#[test]
fn is_library_kind_matches_library_rules() {
    for kind in [
        "rust_prost_library",
        "avro_cc_library",
        "avro_java_library",
        "api_spec_go_client",
        "capnproto_cc_library",
        "_flatbuffers_rust_srcs",
        "thrift_java_library",
    ] {
        assert!(is_library_kind(kind), "{kind}");
    }
    for kind in [
        "proto_library",
        "dx_codegen_shard",
        "prost_codegen_shard",
        "codegen_plan_subject",
        "codegen_shard_writer_bin",
        "",
    ] {
        assert!(!is_library_kind(kind), "{kind}");
    }
}

#[test]
fn a_query_word_is_quoted_without_escapes() {
    for (label, quoted) in [
        (
            "//core/codegen:result_proto",
            "\"//core/codegen:result_proto\"",
        ),
        ("//pkg:my file.py", "\"//pkg:my file.py\""),
        ("//pkg:it's.py", "\"//pkg:it's.py\""),
        ("//pkg:a\"b.py", "'//pkg:a\"b.py'"),
    ] {
        assert_eq!(quote_label(label), quoted, "{label:?}");
    }
}

#[test]
fn expand_roots_unions_schema_with_projections() {
    assert_eq!(
        expand_roots("//core/codegen:result_proto", &[]),
        vec!["//core/codegen:result_proto".to_owned()]
    );
    assert_eq!(
        expand_roots(
            "//core/codegen:result_proto",
            &[
                "//core/codegen:codegen_prost_fixture".to_owned(),
                "//core/codegen:codegen_shard_beta".to_owned(),
                "//core/codegen:codegen_prost_fixture".to_owned(),
            ]
        ),
        vec![
            "//core/codegen:codegen_prost_fixture".to_owned(),
            "//core/codegen:codegen_shard_beta".to_owned(),
            "//core/codegen:result_proto".to_owned(),
        ]
    );
    assert_eq!(
        expand_roots(
            "//core/codegen:codegen_shard_beta",
            &["//core/codegen:codegen_shard_beta".to_owned()]
        ),
        vec!["//core/codegen:codegen_shard_beta".to_owned()]
    );
}

#[test]
fn collect_records_accepts_logical_only_without_artifacts() {
    let outputs = vec![output(
        "//gen:beta",
        vec![(
            "/out/beta.dxcodegen.pb",
            shard_bytes(
                "//gen:beta",
                "rust",
                vec![("gen/beta.rs", "gen", "beta", "")],
            ),
        )],
    )];
    let records = collect_records(&outputs).expect("collect");
    assert_eq!(
        records,
        vec![record(
            "//gen:beta",
            "rust",
            vec![entry("gen/beta.rs", "gen", "beta")]
        )]
    );
}

#[test]
fn collect_records_binds_exec_suffix_to_one_artifact() {
    let outputs = vec![output(
        "//gen:beta",
        vec![
            (
                "/out/beta.dxcodegen.pb",
                shard_bytes(
                    "//gen:beta",
                    "rust",
                    vec![("gen/beta.rs", "gen", "beta", "beta.lib.rs")],
                ),
            ),
            ("/bazel-out/k8-fastbuild/bin/gen/beta.lib.rs", vec![1, 2, 3]),
        ],
    )];
    let records = collect_records(&outputs).expect("collect");
    assert_eq!(
        records,
        vec![record(
            "//gen:beta",
            "rust",
            vec![entry_with_exec("gen/beta.rs", "gen", "beta", "beta.lib.rs")]
        )]
    );
}

#[test]
fn collect_records_rejects_missing_duplicate_and_unreported() {
    let missing = vec![output(
        "//gen:beta",
        vec![(
            "/out/beta.dxcodegen.pb",
            shard_bytes(
                "//gen:beta",
                "rust",
                vec![("gen/beta.rs", "gen", "beta", "beta.lib.rs")],
            ),
        )],
    )];
    assert_eq!(
        collect_records(&missing),
        Err(CollectError::MissingArtifact {
            exec_path: "beta.lib.rs".to_owned(),
            logical_path: "gen/beta.rs".to_owned(),
            producer: "//gen:beta".to_owned(),
        })
    );
    let ambiguous = vec![output(
        "//gen:beta",
        vec![
            (
                "/out/beta.dxcodegen.pb",
                shard_bytes(
                    "//gen:beta",
                    "rust",
                    vec![("gen/beta.rs", "gen", "beta", "beta.lib.rs")],
                ),
            ),
            ("/out/a/beta.lib.rs", vec![1]),
            ("/out/b/beta.lib.rs", vec![2]),
        ],
    )];
    assert!(matches!(
        collect_records(&ambiguous),
        Err(CollectError::DuplicateArtifact { .. })
    ));
    let unreported = vec![output(
        "//gen:beta",
        vec![
            (
                "/out/beta.dxcodegen.pb",
                shard_bytes(
                    "//gen:beta",
                    "rust",
                    vec![("gen/beta.rs", "gen", "beta", "")],
                ),
            ),
            ("/out/beta.lib.rs", vec![1, 2, 3]),
        ],
    )];
    assert_eq!(
        collect_records(&unreported),
        Err(CollectError::UnreportedArtifact {
            path: "/out/beta.lib.rs".to_owned(),
        })
    );
    let shared = vec![output(
        "//gen:beta",
        vec![
            (
                "/out/beta.dxcodegen.pb",
                shard_bytes(
                    "//gen:beta",
                    "rust",
                    vec![
                        ("gen/a.rs", "gen", "a", "shared.lib.rs"),
                        ("gen/b.rs", "gen", "b", "shared.lib.rs"),
                    ],
                ),
            ),
            ("/out/shared.lib.rs", vec![1]),
        ],
    )];
    assert_eq!(collect_plan(&shared).unwrap().projection.len(), 2);
}

#[test]
fn two_producers_of_one_generated_file_project_it_once() {
    let shard =
        |producer| shard_bytes(producer, "rust", vec![("gen/a.rs", "gen", "a", "a.lib.rs")]);
    let outputs = vec![output(
        "//gen:a",
        vec![
            ("/out/a.dxcodegen.pb", shard("//gen:a")),
            ("/out/b.dxcodegen.pb", shard("//gen:b")),
            ("/out/a.lib.rs", vec![1]),
        ],
    )];
    let plan = collect_plan(&outputs).expect("one file at one place");
    assert_eq!(plan.projection.len(), 1);
}

#[test]
fn collect_records_rejects_invalid_shards_with_path() {
    let outputs = vec![output(
        "//gen:evil",
        vec![("/out/evil.dxcodegen.pb", vec![0xff, 0x00, 0x01])],
    )];
    let error = collect_records(&outputs).expect_err("invalid shard");
    assert!(matches!(error, CollectError::Shard { .. }));
    assert!(error.to_string().contains("invalid shard"));
}

#[test]
fn merge_groups_by_owner_and_sorts_entries() {
    let merged = merge_records(&[
        record(
            "//gen:b",
            "rust",
            vec![entry("z.rs", "s", ""), entry("a.rs", "s", "")],
        ),
        record_a(),
        record_a(),
        record("//gen:a", "python", vec![entry("m.py", "s", "")]),
    ]);
    let summary: Vec<(&str, &str, Vec<&str>)> = merged
        .iter()
        .map(|record| {
            (
                record.producer.as_str(),
                record.language.as_str(),
                record
                    .entries
                    .iter()
                    .map(|entry| entry.logical_path.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("//gen:a", "python", vec!["m.py"]),
            ("//gen:alpha", "rust", vec!["src/alpha.rs"]),
            ("//gen:b", "rust", vec!["a.rs", "z.rs"]),
        ]
    );
}

#[test]
fn fingerprint_matches_starlark_rendering() {
    assert_eq!(
        fingerprint(&[record_b(), record_a(), record_a()]).expect("fingerprint"),
        "[{\"entries\":[{\"exec_path\":\"\",\"import_root\":\"src\",\"logical_path\":\"src/alpha.rs\",\"namespace\":\"alpha\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//gen:alpha\"},\
         {\"entries\":[{\"exec_path\":\"\",\"import_root\":\"src\",\"logical_path\":\"src/beta.rs\",\"namespace\":\"beta\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//gen:beta\"}]"
    );
    assert_eq!(
        fingerprint(&[record(
            "//gen:a",
            "rust",
            vec![entry_with_exec("a", "b", "", "out/a.rs")]
        )])
        .expect("fingerprint"),
        "[{\"entries\":[{\"exec_path\":\"out/a.rs\",\"import_root\":\"b\",\"logical_path\":\"a\",\"namespace\":\"\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//gen:a\"}]"
    );
    assert_eq!(
        fingerprint(&[record(
            "//gen:a",
            "rust",
            vec![entry_with_replaces("a", "b", "", "out/a.rs", "a")]
        )])
        .expect("fingerprint"),
        "[{\"entries\":[{\"exec_path\":\"out/a.rs\",\"import_root\":\"b\",\"logical_path\":\"a\",\"namespace\":\"\",\"read_only\":true,\"replaces\":\"a\"}],\"language\":\"rust\",\"producer\":\"//gen:a\"}]"
    );
}

#[test]
fn fingerprint_matches_chain_fixture() {
    let records = vec![
        record(
            "//core/codegen:codegen_shard_beta",
            "rust",
            vec![entry("gen/beta.rs", "gen", "beta")],
        ),
        record(
            "//core/codegen:codegen_shard_alpha",
            "rust",
            vec![entry("gen/alpha.rs", "gen", "alpha")],
        ),
    ];
    assert_eq!(
        fingerprint(&records).expect("fingerprint"),
        "[{\"entries\":[{\"exec_path\":\"\",\"import_root\":\"gen\",\"logical_path\":\"gen/alpha.rs\",\"namespace\":\"alpha\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//core/codegen:codegen_shard_alpha\"},\
         {\"entries\":[{\"exec_path\":\"\",\"import_root\":\"gen\",\"logical_path\":\"gen/beta.rs\",\"namespace\":\"beta\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//core/codegen:codegen_shard_beta\"}]"
    );
}

#[test]
fn fingerprint_matches_prost_fixture() {
    let records = vec![record(
        "//core/codegen:codegen_prost_fixture",
        "rust",
        vec![entry_with_exec(
            "gen/prost_result.rs",
            "gen",
            "result",
            "result_proto.lib.rs",
        )],
    )];
    assert_eq!(
        fingerprint(&records).expect("fingerprint"),
        "[{\"entries\":[{\"exec_path\":\"result_proto.lib.rs\",\"import_root\":\"gen\",\"logical_path\":\"gen/prost_result.rs\",\"namespace\":\"result\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//core/codegen:codegen_prost_fixture\"}]"
    );
}

#[test]
fn fingerprint_escapes_quotes_newlines_and_controls() {
    let records = vec![CodegenRecord {
        entries: vec![CodegenEntry {
            exec_path: "out/a.rs".to_owned(),
            import_root: "src".to_owned(),
            logical_path: "a\"b\nc\u{1}d".to_owned(),
            namespace: "ns\\q".to_owned(),
            replaces: String::new(),
        }],
        language: "rust".to_owned(),
        producer: "//gen:\"a\"\n".to_owned(),
    }];
    let rendered = fingerprint(&records).expect("fingerprint");
    assert!(rendered.contains("\\\""), "{rendered}");
    assert!(rendered.contains("\\n"), "{rendered}");
    assert!(rendered.contains("\\\\"), "{rendered}");
    assert!(rendered.contains("\\u0001"), "{rendered}");
    let parsed: serde_json::Value =
        serde_json::from_str(&rendered).expect("fingerprint is valid JSON");
    assert_eq!(
        parsed[0]["entries"][0]["logical_path"],
        serde_json::Value::String("a\"b\nc\u{1}d".to_owned())
    );
    assert_eq!(
        serde_json::to_string(&parsed).expect("reserialize"),
        rendered
    );
}

#[test]
fn conflict_accepts_disjoint_and_identical_records() {
    assert_eq!(conflict_error(&[record_a(), record_b()]), "");
    assert_eq!(conflict_error(&[record_a(), record_a()]), "");
    assert_eq!(conflict_error(&[]), "");
}

#[test]
fn conflict_lists_every_claimant() {
    assert_eq!(
        conflict_error(&[
            record_a(),
            record(
                "//gen:evil",
                "rust",
                vec![entry("src/alpha.rs", "src", "alpha")]
            ),
        ]),
        "codegen path conflict: logical path 'src/alpha.rs' claimed by //gen:alpha, //gen:evil"
    );
    assert_eq!(
        conflict_error(&[
            record_a(),
            record(
                "//gen:alpha",
                "rust",
                vec![entry("src/alpha.rs", "other", "alpha")]
            ),
        ]),
        "codegen path conflict: logical path 'src/alpha.rs' claimed by //gen:alpha, //gen:alpha"
    );
    assert_eq!(
        conflict_error(&[
            record_a(),
            record(
                "//gen:alpha",
                "rust",
                vec![entry_with_exec("src/alpha.rs", "src", "alpha", "out/a.rs")]
            ),
        ]),
        "codegen path conflict: logical path 'src/alpha.rs' claimed by //gen:alpha, //gen:alpha"
    );
}

#[test]
fn replaces_binds_into_merge_conflict_and_fingerprint() {
    let contracted = record(
        "//gen:alpha",
        "rust",
        vec![entry_with_replaces(
            "src/alpha.rs",
            "src",
            "alpha",
            "out/a.rs",
            "src/alpha.rs",
        )],
    );
    assert_eq!(
        conflict_error(&[contracted.clone(), contracted.clone()]),
        ""
    );
    assert_eq!(
        merge_records(&[contracted.clone(), contracted.clone()]).len(),
        1
    );
    assert_eq!(
        conflict_error(&[
            record(
                "//gen:alpha",
                "rust",
                vec![entry_with_exec("src/alpha.rs", "src", "alpha", "out/a.rs")]
            ),
            contracted,
        ]),
        "codegen path conflict: logical path 'src/alpha.rs' claimed by //gen:alpha, //gen:alpha"
    );
    let plain = fingerprint(&[record(
        "//gen:a",
        "rust",
        vec![entry_with_exec("a", "b", "", "out/a.rs")],
    )])
    .expect("fingerprint");
    let replaced = fingerprint(&[record(
        "//gen:a",
        "rust",
        vec![entry_with_replaces("a", "b", "", "out/a.rs", "a")],
    )])
    .expect("fingerprint");
    assert_ne!(plain, replaced);
    assert!(replaced.contains("\"replaces\":\"a\""), "{replaced}");
}

#[test]
fn collect_records_round_trips_replacement_contract() {
    let outputs = vec![output(
        "//gen:beta",
        vec![
            (
                "/out/beta.dxcodegen.pb",
                shard_bytes_with_replaces(
                    "//gen:beta",
                    "rust",
                    vec![("gen/beta.rs", "gen", "beta", "beta.lib.rs", "gen/beta.rs")],
                ),
            ),
            ("/bazel-out/k8-fastbuild/bin/gen/beta.lib.rs", vec![1, 2, 3]),
        ],
    )];
    let plan = collect_plan(&outputs).expect("collect");
    assert_eq!(
        plan.records,
        vec![record(
            "//gen:beta",
            "rust",
            vec![entry_with_replaces(
                "gen/beta.rs",
                "gen",
                "beta",
                "beta.lib.rs",
                "gen/beta.rs",
            )]
        )]
    );
    assert_eq!(plan.projection.len(), 1);
    assert_eq!(plan.projection[0].logical_path, "gen/beta.rs");
    assert_eq!(plan.projection[0].replaces, "gen/beta.rs");
}

#[test]
fn collect_records_rejects_bad_replacement_contract() {
    let bad = DxCodegenShard {
        producer: "//gen:beta".to_owned(),
        language: "rust".to_owned(),
        entries: vec![DxCodegenEntry {
            logical_path: "gen/beta.rs".to_owned(),
            import_root: "gen".to_owned(),
            namespace: "beta".to_owned(),
            read_only: true,
            exec_path: String::new(),
            replaces: "gen/beta.rs".to_owned(),
        }],
    };
    assert!(
        codegen_shard::encode_validated(&bad).is_err(),
        "replaces without exec must fail shard validation"
    );
}

#[test]
fn collect_plan_merges_hashes_and_sorts_deterministically() {
    let beta = shard_bytes(
        "//gen:beta",
        "rust",
        vec![("src/beta.rs", "src", "beta", "gen/beta.rs")],
    );
    let alpha = shard_bytes(
        "//gen:alpha",
        "rust",
        vec![("src/alpha.rs", "src", "alpha", "gen/alpha.rs")],
    );
    let forward = vec![
        output(
            "//gen:alpha",
            vec![
                ("/out/a.dxcodegen.pb", alpha.clone()),
                ("/bazel-out/k8-fastbuild/bin/gen/alpha.rs", vec![1]),
            ],
        ),
        output(
            "//gen:beta",
            vec![
                ("/out/b.dxcodegen.pb", beta.clone()),
                ("/bazel-out/k8-fastbuild/bin/gen/beta.rs", vec![2]),
            ],
        ),
    ];
    let reverse = vec![
        output(
            "//gen:beta",
            vec![
                ("/out/b.dxcodegen.pb", beta),
                ("/bazel-out/k8-fastbuild/bin/gen/beta.rs", vec![2]),
            ],
        ),
        output(
            "//gen:alpha",
            vec![
                ("/out/a.dxcodegen.pb", alpha),
                ("/bazel-out/k8-fastbuild/bin/gen/alpha.rs", vec![1]),
            ],
        ),
    ];
    let first = collect_plan(&forward).expect("plan");
    let second = collect_plan(&reverse).expect("plan");
    assert_eq!(first, second);
    assert_eq!(first.records.len(), 2);
    assert_eq!(first.records[0].producer, "//gen:alpha");
    assert_eq!(
        first.fingerprint,
        fingerprint(&first.records).expect("fingerprint")
    );
    assert_eq!(first.digest, plan_digest(&first.fingerprint));
    let summary: Vec<(&str, &str)> = first
        .projection
        .iter()
        .map(|leaf| (leaf.logical_path.as_str(), leaf.artifact.as_str()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("src/alpha.rs", "/bazel-out/k8-fastbuild/bin/gen/alpha.rs"),
            ("src/beta.rs", "/bazel-out/k8-fastbuild/bin/gen/beta.rs"),
        ]
    );
}

#[test]
fn collect_plan_rejects_conflicts() {
    let outputs = vec![
        output(
            "//gen:alpha",
            vec![(
                "/out/a.dxcodegen.pb",
                shard_bytes("//gen:alpha", "rust", vec![("src/same.rs", "src", "a", "")]),
            )],
        ),
        output(
            "//gen:evil",
            vec![(
                "/out/e.dxcodegen.pb",
                shard_bytes("//gen:evil", "rust", vec![("src/same.rs", "src", "e", "")]),
            )],
        ),
    ];
    assert_eq!(
        collect_plan(&outputs),
        Err(CollectError::Conflict(
            "codegen path conflict: logical path 'src/same.rs' claimed by //gen:alpha, //gen:evil"
                .to_owned()
        ))
    );
}

#[test]
fn empty_outputs_select_an_empty_plan() {
    let plan = collect_plan(&[]).expect("empty plan");
    assert_eq!(plan.records, Vec::<CodegenRecord>::new());
    assert_eq!(plan.fingerprint, "[]");
    assert_eq!(plan.digest, dx_digest::blake3(b"[]"));
}

#[test]
fn projection_resolves_backed_entries_and_sorts() {
    let outputs = vec![
        output(
            "//gen:beta",
            vec![
                (
                    "/out/beta.dxcodegen.pb",
                    shard_bytes(
                        "//gen:beta",
                        "rust",
                        vec![
                            ("gen/z.rs", "gen", "z", "z.lib.rs"),
                            ("gen/a.rs", "gen", "a", "a.lib.rs"),
                            ("gen/logical.rs", "gen", "logical", ""),
                        ],
                    ),
                ),
                ("/bazel-out/k8-fastbuild/bin/gen/z.lib.rs", vec![1]),
                ("/bazel-out/k8-fastbuild/bin/gen/a.lib.rs", vec![2]),
            ],
        ),
        output(
            "//gen:alpha",
            vec![(
                "/out/alpha.dxcodegen.pb",
                shard_bytes("//gen:alpha", "rust", vec![("gen/m.rs", "gen", "m", "")]),
            )],
        ),
    ];
    let plan = collect_plan(&outputs).expect("plan");
    let projection = &plan.projection;
    let summary: Vec<(&str, &str)> = projection
        .iter()
        .map(|entry| (entry.logical_path.as_str(), entry.artifact.as_str()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("gen/a.rs", "/bazel-out/k8-fastbuild/bin/gen/a.lib.rs"),
            ("gen/z.rs", "/bazel-out/k8-fastbuild/bin/gen/z.lib.rs"),
        ]
    );
    assert_eq!(projection[0].import_root, "gen");
    assert_eq!(projection[0].namespace, "a");
}

#[test]
fn projection_rejects_bad_indexes() {
    let missing_records = vec![record(
        "//gen:beta",
        "rust",
        vec![entry_with_exec("gen/beta.rs", "gen", "beta", "beta.lib.rs")],
    )];
    assert!(matches!(
        plan_projection(&missing_records, &[]),
        Err(CollectError::MissingArtifact { .. })
    ));
    let unreported_outputs = vec![output(
        "//gen:beta",
        vec![
            (
                "/out/beta.dxcodegen.pb",
                shard_bytes(
                    "//gen:beta",
                    "rust",
                    vec![("gen/beta.rs", "gen", "beta", "")],
                ),
            ),
            ("/out/beta.lib.rs", vec![1, 2, 3]),
        ],
    )];
    assert!(matches!(
        collect_plan(&unreported_outputs),
        Err(CollectError::UnreportedArtifact { .. })
    ));
}

#[test]
fn collect_records_counts_one_file_reported_by_two_targets_once() {
    let generated = ("/bazel-out/k8-fastbuild/bin/api/client.ts", vec![1]);
    let outputs = vec![
        output(
            "//api:client_shard",
            vec![
                (
                    "/out/client_shard.dxcodegen.pb",
                    shard_bytes(
                        "//api:client_shard",
                        "typescript",
                        vec![("gen/client.ts", "gen", "pets", "api/client.ts")],
                    ),
                ),
                generated.clone(),
            ],
        ),
        output("//api:client", vec![generated]),
    ];
    let records = collect_records(&outputs).expect("collect");
    assert_eq!(records.len(), 1);
}

#[test]
fn renamed_repo_qualifies_labels() {
    assert_eq!(repository_target("dx"), "@dx//dx:codegen");
    assert_eq!(
        aspect_label("dx"),
        "@dx//core/codegen:codegen.bzl%dx_codegen_plan_aspect"
    );
}

fn client_plan(files: &[&str]) -> CollectedPlan {
    let mut artifacts = vec![(
        "/out/client.dxcodegen.pb",
        shard_bytes(
            "//shop:client",
            "python",
            vec![("gen/client", "gen", "", "shop/client")],
        ),
    )];
    artifacts.extend(files.iter().map(|file| (*file, vec![1])));
    collect_plan(&[output("//shop:client", artifacts)]).expect("collect")
}

#[test]
fn collect_plan_projects_each_file_of_a_generated_directory() {
    let init = "/r/bazel-out/k8-fastbuild/bin/shop/client/__init__.py";
    let pets = "/r/bazel-out/k8-fastbuild/bin/shop/client/api/pets.py";
    let plan = client_plan(&[init, pets]);
    let leaves: Vec<(&str, &str)> = plan
        .projection
        .iter()
        .map(|leaf| (leaf.logical_path.as_str(), leaf.artifact.as_str()))
        .collect();
    assert_eq!(
        leaves,
        vec![
            ("gen/client/__init__.py", init),
            ("gen/client/api/pets.py", pets),
        ]
    );
    assert_ne!(plan.digest, client_plan(&[init]).digest);
}
