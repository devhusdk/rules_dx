use crate::{
    NoticeError, NoticeTextError, join_notice_entries, notice_entry_body, notice_entry_header,
    notice_header_count, notice_text_matches, notice_text_sha256, notice_verify_files,
    parse_notice_manifest, read_texts, render_notice, verify_notice_text, write_notice,
};
use core::iter;
use core::slice;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

fn scratch_dir() -> dx_test_scratch::TempDir {
    dx_test_scratch::tempdir("dx-release-lib-")
}

const FIXTURE_WORDS_A: &str = "Fixture words for demo-lib-a (MIT placeholder).\n";
const FIXTURE_WORDS_B: &str = "Fixture words for demo-lib-b (Apache-2.0 placeholder).\n";

fn fixture_manifest() -> String {
    format!(
        "demo-lib-b|npm|2.3.4|Apache-2.0|demo-lib-b.txt|{}\ndemo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
        notice_text_sha256(FIXTURE_WORDS_B),
        notice_text_sha256(FIXTURE_WORDS_A)
    )
}

fn notice_fixture(dir: &Path) -> (PathBuf, Vec<PathBuf>) {
    let manifest = dir.join("inventory.txt");
    fs::write(&manifest, fixture_manifest()).expect("manifest");
    let first = dir.join("demo-lib-a.txt");
    fs::write(&first, FIXTURE_WORDS_A).expect("words a");
    let second = dir.join("demo-lib-b.txt");
    fs::write(&second, FIXTURE_WORDS_B).expect("words b");
    (manifest, vec![first, second])
}

#[test]
fn notice_manifest_parses_and_sorts() {
    let entries = parse_notice_manifest(&format!(
        "# invented distributed-tier root\n\n{}",
        fixture_manifest()
    ))
    .expect("parse");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].package, "demo-lib-a");
    assert_eq!(entries[1].package, "demo-lib-b");
    drop(parse_notice_manifest("only|four|fields|here|x").expect_err("expected an error"));
    drop(
        parse_notice_manifest(&format!("|npm|1.0.0|MIT|a.txt|{}", "0".repeat(64)))
            .expect_err("expected an error"),
    );
}

#[test]
fn notice_render_is_deterministic_over_input_order() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let first = join_notice_entries(&manifest_text, &texts).expect("join");
    let mut rev = texts;
    rev.reverse();
    let second = join_notice_entries(&manifest_text, &rev).expect("join rev");
    assert_eq!(
        render_notice("//demo:root", &first),
        render_notice("//demo:root", &second)
    );
    let text = render_notice("//demo:root", &first);
    assert!(text.starts_with("NOTICE for //demo:root\n"));
    assert!(text.ends_with('\n'));
    assert!(!text.ends_with("\r\n"));
    let first_header = text
        .find("=== demo-lib-a 1.0.0 (MIT) [cargo] ===")
        .expect("a header");
    let second_header = text
        .find("=== demo-lib-b 2.3.4 (Apache-2.0) [npm] ===")
        .expect("b header");
    assert!(first_header < second_header);
    assert!(text.contains("Fixture words for demo-lib-a"));
}

#[test]
fn notice_write_rebuilds_byte_identical() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let first = scratch.path().join("first.NOTICE");
    write_notice(&manifest, &first, "//demo:root", &texts, None).expect("first");
    let second = scratch.path().join("second.NOTICE");
    write_notice(&manifest, &second, "//demo:root", &texts, None).expect("second");
    assert_eq!(
        fs::read(&first).expect("read first"),
        fs::read(&second).expect("read second")
    );
    let ok = notice_verify_files(&first, &manifest, &texts).expect("verify");
    assert!(ok.contains("notice OK: 2 entries bundled"));
}

#[test]
fn notice_missing_text_fails_actionable() {
    let scratch = scratch_dir();
    let manifest = scratch.path().join("inventory.txt");
    fs::write(&manifest, "demo-lib-a|cargo|1.0.0|MIT||\n").expect("manifest");
    let out = scratch.path().join("out.NOTICE");
    let err = write_notice(&manifest, &out, "//demo:root", &[], None).expect_err("missing");
    assert!(
        matches!(err, NoticeError::Text(NoticeTextError::NoText { .. })),
        "got {err:?}"
    );
    assert_eq!(
        err.to_string(),
        "notice: missing-notice-text: demo-lib-a@1.0.0 (MIT) ships no LICENSE*/NOTICE* words; record the words in the audited inventory before bundling"
    );
    let (good_manifest, texts) = notice_fixture(scratch.path());
    let notice = scratch.path().join("good.NOTICE");
    write_notice(&good_manifest, &notice, "//demo:root", &texts, None).expect("good");
    fs::write(&notice, "tampered bytes\n").expect("tamper");
    let err_second = notice_verify_files(&notice, &good_manifest, &texts).expect_err("tampered");
    assert!(
        matches!(err_second, NoticeError::NoRoot),
        "got {err_second:?}"
    );
    assert_eq!(
        err_second.to_string(),
        "notice: missing 'NOTICE for <root>' header"
    );
}

#[test]
fn notice_text_map_fails_actionable() {
    let scratch = scratch_dir();
    let err = read_texts(&[PathBuf::from("/")]).expect_err("root has no basename");
    assert!(matches!(err, NoticeError::TextName { .. }), "got {err:?}");
    assert_eq!(
        err.to_string(),
        "notice: text input / has no UTF-8 basename"
    );
    let missing = scratch.path().join("missing.txt");
    let err_sixth = read_texts(slice::from_ref(&missing)).expect_err("missing words");
    assert!(
        matches!(err_sixth, NoticeError::Read(_)),
        "got {err_sixth:?}"
    );
    assert!(
        err_sixth
            .to_string()
            .starts_with(&format!("notice: cannot read {}: ", missing.display())),
        "got {err_sixth}"
    );
    let empty_words = scratch.path().join("empty.txt");
    fs::write(&empty_words, "  \n").expect("empty words");
    let err_seventh = read_texts(slice::from_ref(&empty_words)).expect_err("empty words");
    assert!(
        matches!(err_seventh, NoticeError::EmptyText { .. }),
        "got {err_seventh:?}"
    );
    assert_eq!(
        err_seventh.to_string(),
        format!(
            "notice: missing-notice-text: {} is empty",
            empty_words.display()
        )
    );
    let err_eighth = join_notice_entries("# no packages\n", &[]).expect_err("no entries");
    assert!(
        matches!(err_eighth, NoticeError::NoEntries),
        "got {err_eighth:?}"
    );
    assert_eq!(
        err_eighth.to_string(),
        "notice: manifest lists no packages; refusing empty NOTICE"
    );
    let err_ninth = join_notice_entries("a|b\n", &[]).expect_err("bad manifest");
    assert!(
        matches!(err_ninth, NoticeError::Manifest(_)),
        "got {err_ninth:?}"
    );
    let other_words = scratch.path().join("demo-lib-b.txt");
    fs::write(&other_words, "Fixture words for demo-lib-b.\n").expect("words b");
    let err_tenth = join_notice_entries(
        &format!(
            "demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
            "0".repeat(64)
        ),
        &[other_words],
    )
    .expect_err("no matching input");
    assert!(
        matches!(err_tenth, NoticeError::NoMatch { .. }),
        "got {err_tenth:?}"
    );
    assert_eq!(
        err_tenth.to_string(),
        "notice: missing-notice-text: demo-lib-a@1.0.0 (MIT) names text 'demo-lib-a.txt' with no matching input file (matched by whole path-component suffix)"
    );
}

#[test]
fn notice_text_inputs_match_by_path_suffix() {
    let scratch = scratch_dir();
    let first = scratch.path().join("a").join("LICENSE");
    let second = scratch.path().join("b").join("LICENSE");
    for (path, words) in [(&first, "Words for a.\n"), (&second, "Words for b.\n")] {
        fs::create_dir_all(path.parent().expect("parent")).expect("license dir");
        fs::write(path, words).expect("license words");
    }
    let both = [first.clone(), second.clone()];
    assert_eq!(read_texts(&both).expect("same basename reads").len(), 2);
    let twice = [first.clone(), first.clone()];
    assert_eq!(read_texts(&twice).expect("same path twice").len(), 1);
    let joined = join_notice_entries(
        &format!(
            "demo-lib-a|cargo|1.0.0|MIT|a/LICENSE|{}\ndemo-lib-b|npm|1.0.0|MIT|b/LICENSE|{}\n",
            notice_text_sha256("Words for a.\n"),
            notice_text_sha256("Words for b.\n")
        ),
        &both,
    )
    .expect("per-package paths join");
    assert_eq!(joined[0].1, "Words for a.\n");
    assert_eq!(joined[1].1, "Words for b.\n");
    let mut rev = both.clone();
    rev.reverse();
    for inputs in [&both[..], &rev[..]] {
        let err_tenth_second = join_notice_entries(
            &format!(
                "demo-lib-a|cargo|1.0.0|MIT|LICENSE|{}\n",
                notice_text_sha256("Words for a.\n")
            ),
            inputs,
        )
        .expect_err("bare basename is ambiguous");
        assert!(
            matches!(err_tenth_second, NoticeError::Ambiguous { .. }),
            "got {err_tenth_second:?}"
        );
        let err_tenth_third = err_tenth_second.to_string();
        assert!(
            err_tenth_third.contains("ambiguous-notice-text"),
            "got {err_tenth_third}"
        );
        let want = format!(
            "matches 2 inputs: {}, {}",
            first.display(),
            second.display()
        );
        assert!(
            err_tenth_third.contains(&want),
            "want {want}, got {err_tenth_third}"
        );
        assert!(
            err_tenth_third.contains("lengthen the manifest path"),
            "got {err_tenth_third}"
        );
    }
}

#[test]
fn notice_text_suffix_match_is_component_wise() {
    let scratch = scratch_dir();
    let inputs: Vec<(PathBuf, ())> = ["x/a/LICENSE", "x/ba/LICENSE", "y/NOTLICENSE"]
        .iter()
        .map(|path| (PathBuf::from(path), ()))
        .chain(iter::once((scratch.path().join("abs").join("COPYING"), ())))
        .collect();
    let found = |want: &str| -> Vec<String> {
        notice_text_matches(want, &inputs)
            .iter()
            .map(|pair| pair.0.display().to_string())
            .collect()
    };
    assert_eq!(found("a/LICENSE"), vec!["x/a/LICENSE"]);
    assert_eq!(found("x/a/LICENSE"), vec!["x/a/LICENSE"]);
    assert_eq!(found("LICENSE"), vec!["x/a/LICENSE", "x/ba/LICENSE"]);
    assert_eq!(
        found("LICENSE".trim_start_matches('L')),
        Vec::<String>::new()
    );
    assert_eq!(found("NOTLICENSE"), vec!["y/NOTLICENSE"]);
    assert_eq!(
        found("abs/COPYING"),
        vec![
            scratch
                .path()
                .join("abs")
                .join("COPYING")
                .display()
                .to_string()
        ]
    );
    let mut rev = inputs.clone();
    rev.reverse();
    let rev_found: Vec<String> = notice_text_matches("LICENSE", &rev)
        .iter()
        .map(|pair| pair.0.display().to_string())
        .collect();
    assert_eq!(rev_found, found("LICENSE"));
}

#[test]
fn notice_manifest_rejects_unsafe_text_paths() {
    for bad in ["/abs", "a/../b", "a//b", "./a", "a\\b", "a/", ".."] {
        let err = parse_notice_manifest(&format!(
            "# header\ndemo-lib-a|cargo|1.0.0|MIT|{bad}|{}\n",
            "0".repeat(64)
        ))
        .expect_err(bad);
        assert!(err.message().contains("line 2"), "{bad}: got {err}");
        assert!(
            err.message().contains(&format!("text '{bad}'")),
            "{bad}: got {err}"
        );
    }
    for good in ["LICENSE", "cargo/serde/LICENSE", "a.b/LICENSE-MIT"] {
        drop(
            parse_notice_manifest(&format!(
                "demo-lib-a|cargo|1.0.0|MIT|{good}|{}\n",
                "0".repeat(64)
            ))
            .expect(good),
        );
    }
}

#[test]
fn notice_manifest_rejects_duplicate_identity() {
    let sha = "0".repeat(64);
    let err = parse_notice_manifest(&format!(
        "shared|npm|1.0.0|MIT|npm/LICENSE|{sha}\nother|npm|1.0.0|MIT|o/LICENSE|{sha}\nshared|npm|1.0.0|MIT|x/LICENSE|{sha}\n"
    ))
    .expect_err("duplicate identity");
    assert!(
        err.message()
            .contains("duplicate entry shared@1.0.0 (MIT) [npm]"),
        "got {err}"
    );
    let entries = parse_notice_manifest(&format!(
        "shared|npm|1.0.0|MIT|npm/shared/LICENSE|{sha}\nshared|cargo|1.0.0|MIT|cargo/shared/LICENSE|{sha}\n"
    ))
    .expect("same package in two sets");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].set, "cargo");
    assert_eq!(entries[1].set, "npm");
}

#[test]
fn notice_verify_rejects_repeated_header() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let entries = parse_notice_manifest(&manifest_text).expect("parse");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    let header = "=== demo-lib-b 2.3.4 (Apache-2.0) [npm] ===";
    assert_eq!(notice_header_count(&text, header), 1);
    let repeated = format!("{text}{header}\n{FIXTURE_WORDS_B}");
    assert_eq!(notice_header_count(&repeated, header), 2);
    let err = verify_notice_text(&repeated, &entries).expect_err("repeated header");
    assert!(
        matches!(err, NoticeTextError::RepeatedHeader { .. }),
        "got {err:?}"
    );
    assert!(
        err.to_string()
            .contains(&format!("NOTICE repeats entry header '{header}'")),
        "got {err}"
    );
}

#[test]
fn notice_same_package_two_sets_renders_two_headers() {
    let scratch = scratch_dir();
    let cargo = scratch.path().join("cargo").join("shared").join("LICENSE");
    let npm = scratch.path().join("npm").join("shared").join("LICENSE");
    for (path, words) in [
        (&cargo, "Cargo words for shared.\n"),
        (&npm, "Npm words for shared.\n"),
    ] {
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, words).expect("words");
    }
    let manifest_text = format!(
        "shared|npm|1.0.0|MIT|npm/shared/LICENSE|{}\nshared|cargo|1.0.0|MIT|cargo/shared/LICENSE|{}\n",
        notice_text_sha256("Npm words for shared.\n"),
        notice_text_sha256("Cargo words for shared.\n")
    );
    let entries = parse_notice_manifest(&manifest_text).expect("parse");
    let joined = join_notice_entries(&manifest_text, &[npm, cargo]).expect("join");
    let text = render_notice("//demo:root", &joined);
    assert_eq!(verify_notice_text(&text, &entries), Ok(2));
    let headers: Vec<String> = entries.iter().map(notice_entry_header).collect();
    assert_eq!(
        headers,
        vec![
            "=== shared 1.0.0 (MIT) [cargo] ===".to_owned(),
            "=== shared 1.0.0 (MIT) [npm] ===".to_owned()
        ]
    );
    assert_eq!(
        notice_entry_body(&text, &headers[0], &headers),
        Some("Cargo words for shared.\n")
    );
    assert_eq!(
        notice_entry_body(&text, &headers[1], &headers),
        Some("Npm words for shared.\n")
    );
}

#[test]
fn notice_verify_rejects_drift_after_first_line() {
    let scratch = scratch_dir();
    let manifest = scratch.path().join("inventory.txt");
    let drift_words = "First line of the words.\nSecond line of the words.\n";
    fs::write(
        &manifest,
        format!(
            "demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
            notice_text_sha256(drift_words)
        ),
    )
    .expect("manifest");
    let words = scratch.path().join("demo-lib-a.txt");
    fs::write(&words, drift_words).expect("words");
    let texts = [words];
    let notice = scratch.path().join("out.NOTICE");
    write_notice(&manifest, &notice, "//demo:root", &texts, None).expect("write");
    assert!(
        notice_verify_files(&notice, &manifest, &texts)
            .expect("verify")
            .starts_with("notice OK")
    );
    let text = fs::read_to_string(&notice).expect("read notice");
    let drifted = text.replace("Second line of the words.", "Other second line.");
    assert_ne!(drifted, text);
    fs::write(&notice, &drifted).expect("drifted");
    let err = notice_verify_files(&notice, &manifest, &texts).expect_err("drifted line 2");
    assert!(
        err.to_string().contains("NOTICE missing words for"),
        "got {err}"
    );
    fs::write(&notice, format!("{text}Extra appended line.\n")).expect("appended");
    let err_second = notice_verify_files(&notice, &manifest, &texts).expect_err("extra line");
    assert!(
        err_second.to_string().contains("NOTICE missing words for"),
        "got {err_second}"
    );
}

#[test]
fn notice_manifest_requires_six_fields() {
    let err = parse_notice_manifest("demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt\n")
        .expect_err("five fields");
    assert!(err.message().contains("want 6"), "got {err}");
    assert!(err.message().contains("line 1"), "got {err}");
    assert!(err.message().ends_with("got 5"), "got {err}");
}

#[test]
fn notice_manifest_rejects_bad_digest() {
    for bad in ["", "abc", &"A".repeat(64), &"g".repeat(64)] {
        let err = parse_notice_manifest(&format!("demo-lib-a|cargo|1.0.0|MIT|a.txt|{bad}\n"))
            .expect_err("bad digest");
        assert!(
            err.message().contains("line 1") && err.message().contains("sha256"),
            "got {err}"
        );
    }
    let err = parse_notice_manifest(&format!("demo-lib-a|cargo|1.0.0|MIT||{}\n", "0".repeat(64)))
        .expect_err("digest without text");
    assert!(err.message().contains("sha256 must be empty"), "got {err}");
}

#[test]
fn notice_text_sha256_matches_rendered_body() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    let headers: Vec<String> = joined
        .iter()
        .map(|pair| notice_entry_header(&pair.0))
        .collect();
    for pair in &joined {
        let body = notice_entry_body(&text, &notice_entry_header(&pair.0), &headers).expect("body");
        assert_eq!(dx_digest::sha256_hex(body.as_bytes()), pair.0.text_sha256);
    }
    assert_eq!(notice_text_sha256("x\n\n\n"), notice_text_sha256("x"));
}

#[test]
fn notice_gen_rejects_text_digest_drift() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    fs::write(&texts[0], "Edited words.\n").expect("drift");
    let out = scratch.path().join("out.NOTICE");
    let err = write_notice(&manifest, &out, "//demo:root", &texts, None).expect_err("drift");
    let err_third = err.to_string();
    assert!(err_third.contains("notice-text-digest"), "got {err_third}");
    assert!(
        err_third.contains("demo-lib-a@1.0.0 (MIT)"),
        "got {err_third}"
    );
    assert!(err_third.contains("manifest records"), "got {err_third}");
    assert!(!out.exists());
}

#[test]
fn verify_notice_text_binds_bodies_and_rejects_extras() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let entries = parse_notice_manifest(&manifest_text).expect("parse");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    assert_eq!(verify_notice_text(&text, &entries), Ok(2));

    let headers_only = "NOTICE for //demo:root\n=== demo-lib-a 1.0.0 (MIT) [cargo] ===\n=== demo-lib-b 2.3.4 (Apache-2.0) [npm] ===\n";
    let err = verify_notice_text(headers_only, &entries).expect_err("headers only");
    assert!(
        matches!(err, NoticeTextError::EmptyBody { .. }),
        "got {err:?}"
    );
    assert_eq!(
        err.to_string(),
        "NOTICE missing words for demo-lib-a@1.0.0 (MIT): entry body is empty"
    );

    let changed = text.replace(
        "Fixture words for demo-lib-a",
        "Fixture word for demo-lib-a",
    );
    let err_second = verify_notice_text(&changed, &entries).expect_err("one word");
    assert!(
        matches!(err_second, NoticeTextError::BodyDigest { .. }),
        "got {err_second:?}"
    );
    let err_fourth = err_second.to_string();
    assert!(
        err_fourth.contains("NOTICE missing words for demo-lib-a@1.0.0 (MIT)"),
        "got {err_fourth}"
    );
    assert!(err_fourth.contains("manifest records"), "got {err_fourth}");

    let extra = format!("{text}=== other 1.0.0 (MIT) [cargo] ===\nSneaky.\n");
    let err_fifth = verify_notice_text(&extra, &entries).expect_err("extra section");
    assert!(
        matches!(err_fifth, NoticeTextError::BodyDigest { .. }),
        "got {err_fifth:?}"
    );
    assert!(
        err_fifth.to_string().contains("NOTICE missing words"),
        "got {err_fifth}"
    );

    let preamble = text.replacen("do not edit.", "do not edit. Extra.", 1);
    let err_sixth = verify_notice_text(&preamble, &entries).expect_err("preamble");
    assert_eq!(err_sixth, NoticeTextError::Outside);
    assert_eq!(
        err_sixth.to_string(),
        "NOTICE has content outside the audited entries"
    );

    let crlf = text.replace('\n', "\r\n");
    drop(verify_notice_text(&crlf, &entries).expect_err("expected an error"));

    let err_third = verify_notice_text("plain\n", &entries).expect_err("no header");
    assert_eq!(err_third, NoticeTextError::NoRoot);
    assert_eq!(
        err_third.to_string(),
        "NOTICE missing 'NOTICE for <root>' header"
    );
    let err_seventh = verify_notice_text(&text, &[]).expect_err("no entries");
    assert_eq!(err_seventh, NoticeTextError::NoEntries);
    assert_eq!(
        err_seventh.to_string(),
        "notice manifest lists no packages; refusing empty NOTICE"
    );
}

#[test]
fn notice_entry_body_bounds_by_next_header() {
    let scratch = scratch_dir();
    let (manifest, texts) = notice_fixture(scratch.path());
    let manifest_text = fs::read_to_string(&manifest).expect("read");
    let joined = join_notice_entries(&manifest_text, &texts).expect("join");
    let text = render_notice("//demo:root", &joined);
    let headers: Vec<String> = joined
        .iter()
        .map(|pair| notice_entry_header(&pair.0))
        .collect();
    for pair in &joined {
        let body =
            notice_entry_body(&text, &notice_entry_header(&pair.0), &headers).expect("entry body");
        assert_eq!(body, pair.1.as_str());
    }
    assert_eq!(
        notice_entry_body(&text, "=== demo-lib-z 9.9.9 (MIT) [cargo] ===", &headers),
        None
    );
    assert_eq!(notice_entry_body(&text, "demo-lib-a 1.0.0", &headers), None);
}

#[test]
fn notice_verify_rejects_unbound_bundles() {
    let scratch = scratch_dir();
    let notice = scratch.path().join("out.NOTICE");
    fs::write(&notice, "NOTICE for //demo:root\n").expect("notice");
    let manifest = scratch.path().join("inventory.txt");
    fs::write(&manifest, "# no packages\n").expect("manifest");
    let err = notice_verify_files(&notice, &manifest, &[]).expect_err("empty manifest");
    assert!(matches!(err, NoticeError::NoEntries), "got {err:?}");
    assert!(err.to_string().contains("lists no packages"), "got {err}");
    fs::write(&manifest, "demo-lib-a|cargo|1.0.0|MIT||\n").expect("manifest");
    let err_second = notice_verify_files(&notice, &manifest, &[]).expect_err("no words");
    assert!(
        matches!(
            err_second,
            NoticeError::Text(NoticeTextError::NoText { .. })
        ),
        "got {err_second:?}"
    );
    assert!(
        err_second
            .to_string()
            .contains("ships no LICENSE*/NOTICE* words"),
        "got {err_second}"
    );
    let bound_words = "Fixture words for demo-lib-a.\n";
    fs::write(
        &manifest,
        format!(
            "demo-lib-a|cargo|1.0.0|MIT|demo-lib-a.txt|{}\n",
            notice_text_sha256(bound_words)
        ),
    )
    .expect("manifest");
    let err_third = notice_verify_files(&notice, &manifest, &[]).expect_err("no matching input");
    assert!(
        matches!(err_third, NoticeError::NoMatch { .. }),
        "got {err_third:?}"
    );
    assert!(
        err_third.to_string().contains("no matching input file"),
        "got {err_third}"
    );
    let words = scratch.path().join("demo-lib-a.txt");
    fs::write(&words, bound_words).expect("words");
    let err_fourth =
        notice_verify_files(&notice, &manifest, slice::from_ref(&words)).expect_err("no header");
    assert!(
        matches!(
            err_fourth,
            NoticeError::Text(NoticeTextError::MissingHeader { .. })
        ),
        "got {err_fourth:?}"
    );
    assert!(
        err_fourth.to_string().contains("missing entry header"),
        "got {err_fourth}"
    );
    fs::write(
        &notice,
        "NOTICE for //demo:root\n=== demo-lib-a 1.0.0 (MIT) [cargo] ===\nOther words.\n",
    )
    .expect("notice header only");
    let err_fifth = notice_verify_files(&notice, &manifest, &[words]).expect_err("no words bound");
    assert!(
        matches!(
            err_fifth,
            NoticeError::Text(NoticeTextError::BodyDigest { .. })
        ),
        "got {err_fifth:?}"
    );
    assert!(
        err_fifth.to_string().contains("NOTICE missing words for"),
        "got {err_fifth}"
    );
}
