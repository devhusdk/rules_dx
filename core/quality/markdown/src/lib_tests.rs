use super::check::{FindingLine, run};
use super::entry::run_process;
use super::*;
use std::fs;

fn kinds(outcome: &CheckOutcome) -> Vec<(u32, FindingKind)> {
    outcome
        .findings
        .iter()
        .map(|item| (item.line, item.kind))
        .collect()
}

fn assert_clean(text: &str) {
    let outcome = check_markdown(text);
    assert!(outcome.findings.is_empty(), "{:?}", outcome.findings);
}

#[test]
fn multiple_h1_is_a_finding() {
    let outcome = check_markdown("# One\n\n# Two\n");
    assert_eq!(kinds(&outcome), vec![(3, FindingKind::HeadingHierarchy)]);
}

#[test]
fn missing_h1_is_a_finding() {
    let outcome = check_markdown("## Only\n");
    assert_eq!(kinds(&outcome), vec![(1, FindingKind::HeadingHierarchy)]);
}

#[test]
fn skipped_level_is_a_finding() {
    let outcome = check_markdown("# T\n\n### Deep\n");
    assert_eq!(kinds(&outcome), vec![(3, FindingKind::HeadingHierarchy)]);
}

#[test]
fn fence_without_language_is_a_finding() {
    let outcome = check_markdown("# T\n\n```\ncode\n```\n");
    assert_eq!(
        kinds(&outcome),
        vec![(3, FindingKind::MissingCodeFenceLanguage)]
    );
}

#[test]
fn unclosed_fence_is_a_finding() {
    let outcome = check_markdown("# T\n\n```rust\ncode\n");
    assert_eq!(kinds(&outcome), vec![(3, FindingKind::UnclosedCodeFence)]);
}

#[test]
fn fence_closed_by_longer_run_reopens_after() {
    let text = "# T\n\n```rust\n````\n```\n";
    let outcome = check_markdown(text);
    assert_eq!(
        kinds(&outcome),
        vec![
            (5, FindingKind::MissingCodeFenceLanguage),
            (5, FindingKind::UnclosedCodeFence),
        ]
    );
}

#[test]
fn unclosed_tilde_fence_is_a_finding() {
    let outcome = check_markdown("# T\n\n~~~\ncode\n");
    assert_eq!(
        kinds(&outcome),
        vec![
            (3, FindingKind::MissingCodeFenceLanguage),
            (3, FindingKind::UnclosedCodeFence),
        ]
    );
}

#[test]
fn fence_info_with_extra_words_has_language() {
    let text = "# T\n\n```rust foo\ncode\n```\n";
    assert_clean(text);
}

#[test]
fn unclosed_fence_hides_rest_of_document() {
    let text = "# T\n\n```rust\n[gone](gone.md)\n\n## Late\n";
    let outcome = check_markdown(text);
    assert_eq!(kinds(&outcome), vec![(3, FindingKind::UnclosedCodeFence)]);
}

#[test]
fn indented_code_content_is_suppressed() {
    let text = "# T\n\n    [gone](gone.md)\n\n    ## Fake\n";
    assert_clean(text);
}

#[test]
fn links_inside_fences_and_code_spans_are_ignored() {
    let text = "# T\n\n```text\n[gone](gone.md)\n```\n\n`[gone](gone.md)`\n";
    assert_clean(text);
}

#[test]
fn html_block_content_is_ignored() {
    let text = "# T\n\n<div>\n# Fake\n[gone](gone.md)\n</div>\n";
    assert_clean(text);
}

#[test]
fn blockquote_heading_is_not_a_heading() {
    assert_clean("> # Quoted\n");
}

#[test]
fn bare_brackets_without_definition_are_literal_text() {
    let text = "# T\n\nA [bracket] aside.\n";
    assert_clean(text);
}

#[test]
fn tilde_run_inside_backtick_fence_is_content() {
    let text = "# T\n\n```rust\n~~~\n```\n";
    assert_clean(text);
}

#[test]
fn empty_h1_counts_as_the_single_h1() {
    assert_clean("#\n\nText.\n");
}

#[test]
fn multiline_code_span_hides_autolink() {
    let text = "# T\n\nRun (`dump <pkg> [-o out]\n[-f]`, more).\n";
    assert_clean(text);
}

#[test]
fn span_closer_misread_as_opener_is_fixed_across_lines() {
    let text = "# T\n\nUnset under `bazel\ntest`. Resolve `$WS/<short_path>` here.\n";
    assert_clean(text);
}

#[test]
fn bare_hash_anchor_links_to_top() {
    assert_clean("# T\n\nBack to [top](#).\n");
}

#[test]
fn slug_matches_github_fixtures() {
    assert_eq!(
        slug("\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}"),
        "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}"
    );
    assert_eq!(slug("\u{4f60}\u{597d}"), "\u{4f60}\u{597d}");
    assert_eq!(slug("\u{1f604} emoji"), "-emoji");
    assert_eq!(slug("\u{c6}\u{fa}\u{171}"), "\u{e6}\u{fa}\u{171}");
    assert_eq!(slug("a   b"), "a---b");
    assert_eq!(slug("rules_android"), "rules_android");
    assert_eq!(slug("C# basics"), "c-basics");
    assert_eq!(slug("x\u{b2}"), "x");
    assert_eq!(slug("dx check --here"), "dx-check---here");
}

#[test]
fn unicode_anchors_resolve() {
    let text = "# T\n\n## \u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}\n\n## \u{4f60}\u{597d}\n\nSee [ru](#\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}) and [zh](#\u{4f60}\u{597d}).\n";
    assert_clean(text);
    let emoji_text = "# T\n\n## \u{1f604} emoji\n\n## \u{c6}\u{fa}\u{171}\n\nSee [e](#-emoji) and [a](#\u{e6}\u{fa}\u{171}).\n";
    let emoji_outcome = check_markdown(emoji_text);
    assert!(
        emoji_outcome.findings.is_empty(),
        "{:?}",
        emoji_outcome.findings
    );
}

#[test]
fn indented_fence_and_heading_are_literal_text() {
    let text = "# T\n\n    ```\n    code\n    ```\n\n    ## Not a heading\n";
    assert_clean(text);
}

#[test]
fn backtick_in_info_string_is_not_a_fence() {
    assert_clean("# T\n\n```a`b\n");
}

#[test]
fn hash_without_space_is_not_a_heading() {
    assert_clean("# T\n\n#Nope\n");
}

#[test]
fn closing_hashes_strip_from_heading_text() {
    let text = "# T\n\n## Title ##\n\nSee [t](#title).\n";
    assert_clean(text);
}

#[test]
fn hash_inside_heading_text_is_kept() {
    let text = "# T\n\n## C# basics\n\nSee [c](#c-basics).\n";
    assert_clean(text);
}

#[test]
fn empty_definition_label_is_not_a_definition() {
    assert_clean("# T\n\n[]: other.md\n");
}

#[test]
fn definition_without_target_is_not_a_definition() {
    assert_clean("# T\n\n[ref]:\n");
}

#[test]
fn autolink_without_close_is_literal_text() {
    assert_clean("# T\n\na < b\n");
}

#[test]
fn unclosed_bracket_is_literal_text() {
    assert_clean("# T\n\nSee [unclosed here.\n");
}

#[test]
fn unclosed_paren_target_is_literal_text() {
    assert_clean("# T\n\nSee [x](other.md\n");
}

#[test]
fn unclosed_reference_label_is_literal_text() {
    assert_clean("# T\n\nSee [x][label\n");
}

#[test]
fn mismatched_code_span_run_skips_gracefully() {
    let text = "# T\n\n``code` and [ok](#t).\n";
    assert_clean(text);
}

fn checked(files: &[(&str, &[u8])], extra: &[&str]) -> (i32, Result<Vec<String>, String>) {
    let dir = dx_test_scratch::tempdir("quality-markdown-");
    let names: Vec<&str> = files.iter().map(|file| file.0).collect();
    for &(name, bytes) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, bytes).expect("source");
    }
    let list = dir.path().join("files.json");
    let text = serde_json::json!({"sources": names}).to_string();
    fs::write(&list, text).expect("list");
    let (root, list) = (dir.path().display().to_string(), list.display().to_string());
    let args: Vec<String> = ["--root", &root, "--files", &list]
        .iter()
        .chain(extra)
        .map(|&arg| arg.to_owned())
        .collect();
    (run_process(&args), run(&args))
}

#[test]
fn cli_reports_the_findings_of_every_listed_file() {
    const FENCE: &[u8] = b"# T\n\n```\ncode\n```\n";
    for (files, extra, want) in [
        (&[][..], &[][..], &[][..]),
        (
            &[("page.md", b"# T\n\nSee [gone](gone.md#nope).\n".as_slice())],
            &[],
            &[],
        ),
        (
            &[("a=b.md", FENCE), ("d=e/[c] f.md", b"## A\n")],
            &[],
            &[
                ("a=b.md", 3u32, "missing-code-fence-language"),
                ("d=e/[c] f.md", 1, "heading-hierarchy"),
            ],
        ),
        (&[("a.md", FENCE)], &["--kind", "heading-hierarchy"], &[]),
        (
            &[("a.md", FENCE)],
            &["--kind", "missing-code-fence-language"],
            &[("a.md", 3, "missing-code-fence-language")],
        ),
    ] {
        let (code, out) = checked(files, extra);
        assert_eq!(code, 0i32, "{out:?}");
        let found: Vec<serde_json::Value> = out
            .expect("lines")
            .iter()
            .map(|line| serde_json::from_str(line).expect("json line"))
            .collect();
        assert_eq!(found.len(), want.len(), "{found:?}");
        for (report, &(path, line, kind)) in found.iter().zip(want) {
            assert_eq!(report["path"], path);
            assert_eq!(report["line"], line);
            assert_eq!(report["kind"], kind);
        }
    }
}

#[test]
fn cli_errors_exit_two_and_name_the_cause() {
    let clean: &[(&str, &[u8])] = &[("a.md", b"# A\n")];
    for (files, extra, want) in [
        (clean, &["--bogus"][..], "--bogus"),
        (clean, &["oops"], "oops"),
        (clean, &["--kind"], "--kind"),
        (clean, &["--kind", "nope"], "unknown kind \"nope\""),
        (&[("bad.md", &[0xff, 0xfe])], &[], "not UTF-8: bad.md"),
    ] {
        let (code, out) = checked(files, extra);
        let error = out.expect_err(want);
        assert_eq!(code, 2i32, "{error}");
        assert!(error.contains(want), "{error}");
    }
}

#[test]
fn fence_in_blockquote_is_closed() {
    let outcome = check_markdown("# T\n\n> ```sh\n> echo\n> ```\n");
    assert_eq!(kinds(&outcome), vec![]);
}

#[test]
fn fence_in_nested_list_is_closed() {
    let text =
        "# T\n\n- a\n    - b\n\n      ```sh\n      echo\n      ```\n- ```sh\n  echo\n  ```\n";
    let outcome = check_markdown(text);
    assert_eq!(kinds(&outcome), vec![]);
}

#[test]
fn unclosed_fence_in_blockquote_is_a_finding() {
    let outcome = check_markdown("# T\n\n> ```sh\n> echo\n");
    assert_eq!(kinds(&outcome), vec![(3, FindingKind::UnclosedCodeFence)]);
}

#[test]
fn fence_with_four_space_indented_close_text_is_unclosed() {
    let outcome = check_markdown("# T\n\n```sh\necho\n    ```\n");
    assert_eq!(kinds(&outcome), vec![(3, FindingKind::UnclosedCodeFence)]);
}

#[test]
fn quoted_fence_content_that_looks_like_fence_is_unclosed() {
    let outcome = check_markdown("# T\n\n> ```sh\n> > ```\n");
    assert_eq!(kinds(&outcome), vec![(3, FindingKind::UnclosedCodeFence)]);
}

#[test]
fn setext_h1_counts_as_h1() {
    let outcome = check_markdown("Title\n=====\n\n[x](#title)\n\n# Two\n");
    assert_eq!(kinds(&outcome), vec![(6, FindingKind::HeadingHierarchy)]);
}

#[test]
fn front_matter_is_not_a_heading() {
    for text in [
        "---\nname: Question\nassignees: ''\n---\n\n# T\n",
        "---\nname: Question\nassignees: ''\n---\n**Which version?**\n",
        "---\r\nname: Question\r\n---\r\n\r\n# T\r\n",
        "---\nname: Question\n...\n# T\n",
    ] {
        assert_eq!(kinds(&check_markdown(text)), vec![], "{text:?}");
    }
}

#[test]
fn findings_after_front_matter_keep_their_line() {
    let outcome = check_markdown("---\nname: Question\n---\n\n# T\n\n### Deep\n");
    assert_eq!(kinds(&outcome), vec![(7, FindingKind::HeadingHierarchy)]);
}

#[test]
fn unclosed_front_matter_is_text() {
    let outcome = check_markdown("---\n\n# T\n\n### Deep\n");
    assert_eq!(kinds(&outcome), vec![(5, FindingKind::HeadingHierarchy)]);
}

#[test]
fn duplicate_heading_gets_counter_slug() {
    let text = "# T\n\n## A\n\n## A\n\n[x](#a-1)\n";
    assert_eq!(kinds(&check_markdown(text)), vec![]);
}

#[test]
fn quoted_heading_skips_hierarchy() {
    let outcome = check_markdown("# T\n\n> ### Q\n");
    assert_eq!(kinds(&outcome), vec![]);
}

#[test]
fn duplicate_heading_counter_includes_quoted_heading() {
    let text = "# T\n\n> ## A\n\n## A\n\n[x](#a-1)\n";
    assert_eq!(kinds(&check_markdown(text)), vec![]);
}

#[test]
fn cli_kind_ids_are_stable() {
    assert_eq!(
        kind_id(FindingKind::UnclosedCodeFence),
        "unclosed-code-fence"
    );
    assert_eq!(kind_id(FindingKind::HeadingHierarchy), "heading-hierarchy");
    assert_eq!(
        kind_id(FindingKind::MissingCodeFenceLanguage),
        "missing-code-fence-language"
    );
}

#[test]
fn cli_findings_serialize_as_stable_json_lines() {
    let line = FindingLine {
        kind: "heading-hierarchy",
        line: 3,
        message: "a\"b\\c\n\u{e9}\u{2713}",
        path: "p.md",
    };
    assert_eq!(
        serde_json::to_string(&line).expect("serializes"),
        "{\"kind\":\"heading-hierarchy\",\"line\":3,\"message\":\"a\\\"b\\\\c\\n\u{e9}\u{2713}\",\"path\":\"p.md\"}"
    );
}
