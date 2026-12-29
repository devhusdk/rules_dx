use super::keep_sources;

#[test]
fn keeps_listed_sources_under_their_listed_path() {
    let lcov = "SF:/x/execroot/_main/src/a.zig\nDA:1,1\nend_of_record\n\
                SF:/x/lib/std/mem.zig\nDA:2,0\nend_of_record\n\
                SF:src/b.zig\nDA:3,1\nend_of_record\n";
    assert_eq!(
        keep_sources(lcov, &["src/a.zig", "src/b.zig"]),
        "SF:src/a.zig\nDA:1,1\nend_of_record\nSF:src/b.zig\nDA:3,1\nend_of_record\n"
    );
}

#[test]
fn keeps_listed_sources_spelled_with_backslashes() {
    let lcov = "SF:D:\\x\\_main\\src\\a.zig\nDA:1,1\nend_of_record\n\
                SF:src\\b.zig\nDA:3,1\nend_of_record\n";
    assert_eq!(
        keep_sources(lcov, &["src/a.zig", "src/b.zig"]),
        "SF:src/a.zig\nDA:1,1\nend_of_record\nSF:src/b.zig\nDA:3,1\nend_of_record\n"
    );
}

#[test]
fn keeps_exact_match_over_shorter_suffix() {
    let lcov = "SF:tools/main.zig\nDA:1,1\nend_of_record\nSF:main.zig\nDA:2,0\nend_of_record\n";
    assert_eq!(keep_sources(lcov, &["main.zig", "tools/main.zig"]), lcov);
}

#[test]
fn prefers_longest_suffix_in_any_order() {
    let lcov = "SF:/x/_main/tools/main.zig\nDA:1,1\nend_of_record\n\
                SF:/x/_main/main.zig\nDA:2,0\nend_of_record\n";
    let want = "SF:tools/main.zig\nDA:1,1\nend_of_record\nSF:main.zig\nDA:2,0\nend_of_record\n";
    assert_eq!(keep_sources(lcov, &["main.zig", "tools/main.zig"]), want);
    assert_eq!(keep_sources(lcov, &["tools/main.zig", "main.zig"]), want);
}

#[test]
fn drops_external_repository_files_that_share_a_listed_name() {
    let lcov = "SF:/x/execroot/_main/external/rules_zig++zig+zig_sdk/lib/std/math.zig\nDA:1,0\nend_of_record\n\
                SF:external/dep+/math.zig\nDA:2,0\nend_of_record\n\
                SF:/home/u/external/project/math.zig\nDA:3,1\nend_of_record\n";
    assert_eq!(
        keep_sources(lcov, &["math.zig"]),
        "SF:math.zig\nDA:3,1\nend_of_record\n"
    );
}

#[test]
fn keeps_a_source_under_a_workspace_directory_named_external() {
    for spelled in [
        "/home/u/external/math.zig",
        "/home/u/external/project/math.zig",
    ] {
        assert_eq!(
            keep_sources(
                &format!("SF:{spelled}\nDA:1,1\nend_of_record\n"),
                &["math.zig"]
            ),
            "SF:math.zig\nDA:1,1\nend_of_record\n",
            "{spelled}"
        );
    }
}
