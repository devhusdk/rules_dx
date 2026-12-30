use super::{
    Asset, Built, GitHub, PLAN, Pin, PinFile, Pins, Published, Release, SIDECARS, SUMS, built,
    checked, digests, parse_pins, parse_plan, parse_registry, parse_release, planned, publish,
    push, release_name, render_pins, render_plan, render_sums, told_to_wait, verify,
};
use dx_test_scratch::{tempdir, write_file};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::iter;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
struct Fake {
    calls: Vec<String>,
    corrupted: String,
    releases: Vec<Release>,
}

fn names(files: &[PathBuf]) -> String {
    files
        .iter()
        .map(|file| super::file_name(file))
        .collect::<Vec<_>>()
        .join(" ")
}

impl GitHub for Fake {
    fn releases(&mut self) -> Result<Vec<Release>, String> {
        Ok(self.releases.clone())
    }

    fn create(&mut self, tag: &str, notes: &str, files: &[PathBuf]) -> Result<Release, String> {
        self.calls
            .push(format!("create {tag} [{notes}] {}", names(files)));
        let mut created = held(tag, files, true);
        if let Some(digest) = created.assets.get_mut(&self.corrupted) {
            *digest = Some("sha256:00".to_owned());
        }
        Ok(created)
    }

    fn publish(&mut self, id: &str) -> Result<(), String> {
        self.calls.push(format!("publish {id}"));
        Ok(())
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.calls.push(format!("delete {id}"));
        self.releases.retain(|release| release.id != id);
        Ok(())
    }
}

fn held(tag: &str, files: &[PathBuf], draft: bool) -> Release {
    Release {
        assets: files
            .iter()
            .map(|file| {
                let sha = dx_digest::sha256_file_hex(file).expect("digest");
                (super::file_name(file), Some(format!("sha256:{sha}")))
            })
            .collect(),
        draft,
        id: format!("id-{tag}"),
        published: None,
        tag: tag.to_owned(),
    }
}

const REGISTRY: &str = "deadnix linux_x86_64 dx-deadnix-linux-x86_64 linux_x86_64\ndeadnix macos_arm64 dx-deadnix-macos-arm64 macos_arm64\nmaven_resolver any dx-maven-resolver-any.jar linux_x86_64\n";

fn registry() -> Vec<Asset> {
    parse_registry(REGISTRY).expect("registry")
}

fn write_asset(dir: &Path, name: &str, bytes: &str, manifest: &str) {
    write_file(dir, name, bytes);
    write_file(
        dir,
        &format!("{name}.fingerprint"),
        &format!("of {bytes}\n"),
    );
    write_file(dir, &format!("{name}.SOURCE"), manifest);
    write_file(dir, &format!("{name}.source.tar.gz"), "sources");
    write_file(dir, &format!("{name}.licenses.tar.gz"), "texts");
}

fn write_all(dir: &Path, deadnix: &str) {
    write_asset(dir, "dx-deadnix-linux-x86_64", deadnix, "repo rules_dx\n");
    write_asset(dir, "dx-deadnix-macos-arm64", "mac", "repo rules_dx\n");
    write_asset(dir, "dx-maven-resolver-any.jar", "jar", "repo rules_dx\n");
}

fn release(tag: &str, draft: bool) -> Release {
    held(tag, &[], draft)
}

fn pin(release: &str, shas: &[(&str, &str)]) -> Pin {
    Pin {
        fingerprint: BTreeMap::new(),
        key: None,
        release: release.to_owned(),
        sha256: shas
            .iter()
            .map(|(key, sha)| ((*key).to_owned(), (*sha).to_owned()))
            .collect(),
    }
}

#[test]
fn a_release_is_named_by_its_tool_and_the_bytes_and_names_of_its_binaries_in_any_order() {
    let one = [
        ("aa".to_owned(), "x".to_owned()),
        ("bb".to_owned(), "y".to_owned()),
    ];
    let swapped = [one[1].clone(), one[0].clone()];
    let renamed = [one[0].clone(), ("bb".to_owned(), "z".to_owned())];
    let name = release_name("deadnix", &one);
    assert_eq!(name, release_name("deadnix", &swapped));
    assert_ne!(name, release_name("deadnix", &renamed));
    assert_ne!(name, release_name("deadnix", &one[..1]));
    let digest = dx_digest::sha256_hex(b"aa  x\nbb  y\n");
    assert_eq!(name, format!("prebuilt-deadnix-{}", &digest[..12]));
}

#[test]
fn built_pins_each_tool_to_its_binaries_and_ignores_the_sidecars_for_the_name() {
    let dir = tempdir("release-built");
    write_all(dir.path(), "linux");
    let first = built(&registry(), dir.path()).expect("built");
    write_file(
        dir.path(),
        "dx-deadnix-linux-x86_64.source.tar.gz",
        "other sources",
    );
    let same = built(&registry(), dir.path()).expect("built");
    write_file(dir.path(), "dx-deadnix-linux-x86_64", "other bytes");
    let changed = built(&registry(), dir.path()).expect("built");
    assert_eq!(first.pins, same.pins);
    assert_eq!(first.pins["maven_resolver"], changed.pins["maven_resolver"]);
    assert_ne!(
        first.pins["deadnix"].release,
        changed.pins["deadnix"].release
    );
    assert_eq!(
        first.pins["deadnix"].sha256.keys().collect::<Vec<_>>(),
        ["linux_x86_64", "macos_arm64"]
    );
    assert_eq!(
        first.pins["deadnix"].sha256["linux_x86_64"],
        dx_digest::sha256_hex(b"linux")
    );
    assert_eq!(
        names(&first.files["deadnix"]),
        "dx-deadnix-linux-x86_64 dx-deadnix-linux-x86_64.SOURCE dx-deadnix-linux-x86_64.source.tar.gz dx-deadnix-linux-x86_64.licenses.tar.gz dx-deadnix-macos-arm64 dx-deadnix-macos-arm64.SOURCE dx-deadnix-macos-arm64.source.tar.gz dx-deadnix-macos-arm64.licenses.tar.gz"
    );
}

#[test]
fn built_reports_every_missing_file_and_unlicensed_repo_at_once() {
    let dir = tempdir("release-gaps");
    write_all(dir.path(), "linux");
    write_file(
        dir.path(),
        "dx-deadnix-macos-arm64.SOURCE",
        "repo a\nrepo b\nunlicensed a\nunlicensed b\n",
    );
    std::fs::remove_file(dir.path().join("dx-maven-resolver-any.jar.licenses.tar.gz"))
        .expect("remove");
    let error = built(&registry(), dir.path()).expect_err("gaps");
    let path = |name: &str| dir.path().join(name).display().to_string();
    assert_eq!(
        error,
        format!(
            "{}: no licence text for a, b\nnot built: {}",
            path("dx-deadnix-macos-arm64.SOURCE"),
            path("dx-maven-resolver-any.jar.licenses.tar.gz")
        )
    );
}

#[test]
fn built_pins_the_key_the_source_manifests_name_and_rejects_keys_that_differ() {
    let dir = tempdir("release-key");
    write_all(dir.path(), "linux");
    write_file(
        dir.path(),
        "dx-deadnix-linux-x86_64.SOURCE",
        "key k1\nrepo rules_dx\n",
    );
    write_file(
        dir.path(),
        "dx-deadnix-macos-arm64.SOURCE",
        "key k1\nrepo rules_dx\n",
    );
    let keyed = built(&registry(), dir.path()).expect("built");
    write_file(
        dir.path(),
        "dx-deadnix-macos-arm64.SOURCE",
        "key k2\nrepo rules_dx\n",
    );
    let error = built(&registry(), dir.path()).expect_err("keys differ");
    assert_eq!(keyed.pins["deadnix"].key.as_deref(), Some("k1"));
    assert_eq!(keyed.pins["maven_resolver"].key, None);
    assert_eq!(
        error,
        "deadnix: the SOURCE manifests of its binaries name different keys"
    );
}

fn built_from(dir: &Path) -> Built {
    write_all(dir, "linux");
    built(&registry(), dir).expect("built")
}

#[test]
fn verify_lists_the_pinned_binaries_in_sha256sum_format_when_the_rebuild_matches_the_pins() {
    let dir = tempdir("release-verify");
    let built = built_from(dir.path());
    let subjects = verify(&registry(), &built, &built.pins).expect("verify");
    let sha = |bytes: &[u8]| dx_digest::sha256_hex(bytes);
    assert_eq!(
        subjects,
        format!(
            "{}  dx-deadnix-linux-x86_64\n{}  dx-deadnix-macos-arm64\n{}  dx-maven-resolver-any.jar\n",
            sha(b"linux"),
            sha(b"mac"),
            sha(b"jar")
        )
    );
}

#[test]
fn verify_leaves_a_built_tool_without_a_pin_out_of_the_manifest() {
    let dir = tempdir("release-verify-unpinned");
    let built = built_from(dir.path());
    let mut pins = built.pins.clone();
    drop(pins.remove("deadnix"));
    let subjects = verify(&registry(), &built, &pins).expect("verify");
    assert_eq!(
        subjects,
        format!(
            "{}  dx-maven-resolver-any.jar\n",
            dx_digest::sha256_hex(b"jar")
        )
    );
}

#[test]
fn verify_names_the_tool_and_both_sha256s_of_every_pin_the_rebuild_does_not_reproduce() {
    let dir = tempdir("release-verify-mismatch");
    let built = built_from(dir.path());
    let mut pins = built.pins.clone();
    drop(
        pins.get_mut("deadnix")
            .expect("deadnix")
            .sha256
            .insert("linux_x86_64".to_owned(), "aa".to_owned()),
    );
    drop(pins.insert(
        "selene".to_owned(),
        pin("prebuilt-selene-1", &[("linux_x86_64", "bb")]),
    ));
    let error = verify(&registry(), &built, &pins).expect_err("mismatch");
    let sha = |bytes: &[u8]| dx_digest::sha256_hex(bytes);
    assert_eq!(
        error,
        format!(
            "deadnix linux_x86_64: {pins_file} pins sha256 aa, the rebuild built sha256 {}\nselene linux_x86_64: {pins_file} pins sha256 bb, the rebuild built sha256 none",
            sha(b"linux"),
            pins_file = super::PINS
        )
    );
}

#[test]
fn verify_rejects_a_pin_whose_release_name_does_not_match_its_bytes() {
    let dir = tempdir("release-verify-name");
    let built = built_from(dir.path());
    let mut pins = built.pins.clone();
    "prebuilt-deadnix-0".clone_into(&mut pins.get_mut("deadnix").expect("deadnix").release);
    let error = verify(&registry(), &built, &pins).expect_err("renamed");
    assert_eq!(
        error,
        format!(
            "deadnix: {} pins release prebuilt-deadnix-0, the rebuild names it {}",
            super::PINS,
            built.pins["deadnix"].release
        )
    );
}

#[test]
fn verify_rejects_a_pin_whose_key_the_rebuild_does_not_build() {
    let dir = tempdir("release-verify-key");
    let built = built_from(dir.path());
    let mut pins = built.pins.clone();
    pins.get_mut("deadnix").expect("deadnix").key = Some("k0".to_owned());
    let error = verify(&registry(), &built, &pins).expect_err("key");
    assert_eq!(
        error,
        format!(
            "deadnix: {} pins key k0, the rebuild built key none",
            super::PINS
        )
    );
}

fn public(built: &Built) -> Fake {
    Fake {
        releases: built
            .pins
            .iter()
            .map(|(tool, pin)| held(&pin.release, &built.files[tool], false))
            .collect(),
        ..Fake::default()
    }
}

fn digest_of<'gh>(gh: &'gh mut Fake, name: &str) -> &'gh mut Option<String> {
    gh.releases
        .iter_mut()
        .find_map(|release| release.assets.get_mut(name))
        .expect("a published file")
}

fn publish_built(gh: &mut Fake, built: &Built) -> Result<Published, String> {
    publish(gh, built, &digests(built)?, "notes")
}

#[test]
fn publish_changes_no_public_release_that_holds_the_built_bytes() {
    let dir = tempdir("release-same");
    let built = built_from(dir.path());
    let mut gh = public(&built);
    assert_eq!(publish_built(&mut gh, &built), Ok(Published::default()));
    assert_eq!(gh.calls, Vec::<String>::new());
}

#[test]
fn publish_creates_a_missing_release_whole_and_replaces_only_its_left_over_drafts() {
    let dir = tempdir("release-new");
    let built = built_from(dir.path());
    let deadnix = built.pins["deadnix"].release.clone();
    let maven = built.pins["maven_resolver"].release.clone();
    let mut gh = Fake {
        releases: vec![
            Release {
                id: "left-over".to_owned(),
                ..release(&deadnix, true)
            },
            release("prebuilt-other-1", true),
        ],
        ..Fake::default()
    };
    let published = publish_built(&mut gh, &built).expect("publish");
    assert_eq!(published.created, [deadnix.clone(), maven.clone()]);
    assert_eq!(
        gh.calls,
        [
            "delete left-over".to_owned(),
            format!(
                "create {deadnix} [notes] {}",
                names(&built.files["deadnix"])
            ),
            format!("publish id-{deadnix}"),
            format!(
                "create {maven} [notes] {}",
                names(&built.files["maven_resolver"])
            ),
            format!("publish id-{maven}"),
        ]
    );
}

#[test]
fn publish_refuses_a_public_binary_with_another_or_no_digest_before_it_creates_anything() {
    let dir = tempdir("release-digest");
    let built = built_from(dir.path());
    let name = "dx-deadnix-linux-x86_64";
    for (digest, shown) in [(Some("sha256:00".to_owned()), "sha256:00"), (None, "none")] {
        let mut gh = public(&built);
        *digest_of(&mut gh, name) = digest;
        drop(gh.releases.pop());
        let error = publish_built(&mut gh, &built).expect_err("another digest");
        assert!(
            error.contains(&format!(
                "{name} has digest {shown}, this run built sha256:"
            )),
            "{error}"
        );
        assert_eq!(gh.calls, Vec::<String>::new());
    }
}

#[test]
fn publish_refuses_a_public_release_that_lacks_any_file() {
    let dir = tempdir("release-lacks");
    let built = built_from(dir.path());
    for suffix in iter::once("").chain(SIDECARS) {
        let name = format!("dx-deadnix-linux-x86_64{suffix}");
        let mut gh = public(&built);
        for release in &mut gh.releases {
            drop(release.assets.remove(&name));
        }
        let error = publish_built(&mut gh, &built).expect_err("a missing file");
        assert!(error.ends_with(&format!(": {name} is missing")), "{error}");
        assert_eq!(gh.calls, Vec::<String>::new());
    }
}

#[test]
fn publish_keeps_and_reports_a_public_sidecar_that_differs() {
    let dir = tempdir("release-sidecar");
    let built = built_from(dir.path());
    let name = "dx-deadnix-linux-x86_64.source.tar.gz";
    let mut gh = public(&built);
    *digest_of(&mut gh, name) = Some("sha256:00".to_owned());
    let published = publish_built(&mut gh, &built).expect("publish");
    assert_eq!(gh.calls, Vec::<String>::new());
    assert_eq!(published.created, Vec::<String>::new());
    assert!(
        matches!(published.kept.as_slice(), [line] if line.contains(name)),
        "{published:?}"
    );
}

#[test]
fn publish_leaves_a_draft_unpublished_when_github_holds_other_bytes() {
    let dir = tempdir("release-corrupted");
    let built = built_from(dir.path());
    for name in [
        "dx-deadnix-linux-x86_64",
        "dx-deadnix-linux-x86_64.source.tar.gz",
    ] {
        let mut gh = Fake {
            corrupted: name.to_owned(),
            ..Fake::default()
        };
        let error = publish_built(&mut gh, &built).expect_err("corrupted");
        assert!(error.contains(&format!("{name} has digest")), "{error}");
        assert!(
            !gh.calls.iter().any(|call| call.starts_with("publish ")),
            "{:?}",
            gh.calls
        );
    }
}

#[test]
fn a_refused_write_waits_only_as_long_as_github_says() {
    let wait = |head: &str| told_to_wait(head, 1000).map(|wait| wait.as_secs());
    for (head, seconds) in [
        ("HTTP/2.0 403 Forbidden\nRetry-After: 60", Some(60)),
        ("HTTP/2.0 429 Too Many\nretry-after: 0", Some(1)),
        (
            "HTTP/2.0 403 Forbidden\nX-Ratelimit-Remaining: 0\nX-Ratelimit-Reset: 1090",
            Some(90),
        ),
        (
            "HTTP/2.0 403 Forbidden\nX-Ratelimit-Remaining: 7\nX-Ratelimit-Reset: 1090",
            None,
        ),
        ("HTTP/2.0 403 Forbidden", None),
        ("HTTP/2.0 500 Oops\nRetry-After: 60", None),
        ("", None),
    ] {
        assert_eq!(wait(head), seconds, "{head}");
    }
}

fn write_plan(dir: &Path) -> Built {
    let built = built_from(&dir.join("assets"));
    write_file(dir, PLAN, &render_plan(&registry(), &built));
    write_file(dir, SUMS, &render_sums(&digests(&built).expect("digests")));
    built
}

fn read_plan(dir: &Path) -> Result<Built, String> {
    planned(
        dir,
        &dir.join("assets"),
        &dir.join("assets"),
        &BTreeSet::new(),
    )
    .map(|(built, _)| built)
}

fn replace(path: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(path).expect("read");
    assert!(text.contains(from), "{text}");
    std::fs::write(path, text.replace(from, to)).expect("write");
}

#[test]
fn a_plan_gives_back_the_pins_of_the_files_it_names() {
    let dir = tempdir("release-plan");
    let built = write_plan(dir.path());
    let planned = read_plan(dir.path()).expect("planned");
    assert_eq!(planned.pins, built.pins);
    assert_eq!(planned.files, built.files);
}

#[test]
fn a_plan_with_a_forged_release_or_hash_or_other_bytes_is_refused() {
    let dir = tempdir("release-forged");
    let built = write_plan(dir.path());
    let release = &built.pins["deadnix"].release;
    replace(
        &dir.path().join(PLAN),
        release,
        "prebuilt-deadnix-0123456789ab",
    );
    let forged_name = read_plan(dir.path()).expect_err("a forged release");
    assert!(
        forged_name.contains("deadnix names release \"prebuilt-deadnix-0123456789ab\""),
        "{forged_name}"
    );

    drop(write_plan(dir.path()));
    let sha = dx_digest::sha256_hex(b"linux");
    replace(&dir.path().join(SUMS), &sha, &"0".repeat(64));
    let forged_hash = read_plan(dir.path()).expect_err("a forged hash");
    assert!(forged_hash.contains(&sha), "{forged_hash}");

    drop(write_plan(dir.path()));
    write_file(
        dir.path(),
        "assets/dx-deadnix-linux-x86_64.source.tar.gz",
        "other sources",
    );
    let other_sidecar = read_plan(dir.path()).expect_err("other sources");
    assert!(
        other_sidecar.contains("dx-deadnix-linux-x86_64.source.tar.gz"),
        "{other_sidecar}"
    );

    drop(write_plan(dir.path()));
    write_file(dir.path(), "assets/dx-deadnix-linux-x86_64", "other bytes");
    drop(read_plan(dir.path()).expect_err("other bytes"));
}

#[test]
fn a_plan_without_the_sources_or_licences_of_a_file_is_refused() {
    let dir = tempdir("release-plan-gaps");
    for suffix in SIDECARS {
        let _built = write_plan(dir.path());
        let name = format!("dx-deadnix-linux-x86_64{suffix}");
        std::fs::remove_file(dir.path().join("assets").join(&name)).expect("remove");
        let error = read_plan(dir.path()).expect_err("a missing sidecar");
        assert!(error.contains(&name), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn a_plan_whose_file_is_a_link_in_either_build_is_refused() {
    for build in ["assets", "second"] {
        let dir = tempdir("release-plan-link");
        let _built = write_plan(dir.path());
        let _second = built_from(&dir.path().join("second"));
        let file = dir.path().join(build).join("dx-deadnix-linux-x86_64");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::rename(&file, &elsewhere).expect("rename");
        std::os::unix::fs::symlink(&elsewhere, &file).expect("symlink");
        assert_eq!(
            planned(
                dir.path(),
                &dir.path().join("assets"),
                &dir.path().join("second"),
                &BTreeSet::new()
            )
            .expect_err("a link"),
            "not a file but a link: dx-deadnix-linux-x86_64"
        );
    }
}

#[test]
fn a_plan_names_only_plain_assets_and_tools_once() {
    let entry = |name: &str, key: &str, release: &str, tool: &str| {
        format!(r#""{name}": {{"key": "{key}", "release": "{release}", "tool": "{tool}"}}"#)
    };
    let good = entry("dx-a-1", "k", "r", "a");
    drop(parse_plan(&format!("{{{good}}}")).expect("a good plan"));
    let mut bad = vec![
        "[]".to_owned(),
        "{}".to_owned(),
        r#"{"dx-a-1": {"key": "k", "tool": "a"}}"#.to_owned(),
        format!("{{{good}, {}}}", entry("dx-a-2", "k", "r", "a")),
        format!("{{{good}, {}}}", entry("dx-a-2", "l", "s", "a")),
    ];
    for name in [
        "",
        "a",
        "--repo",
        "dx-a/../../b",
        "dx-a\\\\b",
        "dx-a#label",
        "dx-a*",
        "dx-a\\n",
        "dx-a.SOURCE",
    ] {
        bad.push(format!("{{{}}}", entry(name, "k", "r", "a")));
    }
    for tool in ["", "A", "a-b", "../a", "a b"] {
        bad.push(format!("{{{}}}", entry("dx-a-1", "k", "r", tool)));
    }
    for key in ["", "a b", "a\\n", "../a"] {
        bad.push(format!("{{{}}}", entry("dx-a-1", key, "r", "a")));
    }
    for plan in bad {
        drop(parse_plan(&plan).expect_err(&plan));
    }
}

#[test]
fn a_listed_release_keeps_its_id_and_a_digest_github_does_not_have() {
    let line = r#"{"id": 7, "tag": "t", "draft": true, "published": 9, "assets": [{"name": "a", "digest": "sha256:1"}, {"name": "b", "digest": null}]}"#;
    assert_eq!(
        parse_release(line),
        Ok(Release {
            assets: [
                ("a".to_owned(), Some("sha256:1".to_owned())),
                ("b".to_owned(), None)
            ]
            .into(),
            draft: true,
            id: "7".to_owned(),
            published: Some(9),
            tag: "t".to_owned(),
        })
    );
    for bad in ["", "{}", r#"{"tag": "t", "draft": true, "assets": []}"#] {
        drop(parse_release(bad).expect_err(bad));
    }
}

#[cfg(unix)]
#[test]
fn pins_are_never_written_through_a_link_of_the_branch() {
    let text = r#"{"tools": {}, "urls": ["https://prebuilts/{release}/{asset}"]}"#;
    for link in ["cli/prebuilt/prebuilt.json", "cli/prebuilt", "cli"] {
        let dir = tempdir("release-pins-link");
        write_file(dir.path(), "branch/cli/prebuilt/prebuilt.json", text);
        let branch = dir.path().join("branch");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::rename(branch.join(link), &elsewhere).expect("rename");
        std::os::unix::fs::symlink(&elsewhere, branch.join(link)).expect("symlink");
        let error = super::write_pins(&branch, Pins::new()).expect_err("a link");
        assert!(error.contains("is a link to"), "{error}");
        let kept = std::fs::read_to_string(branch.join("cli/prebuilt/prebuilt.json"));
        assert_eq!(kept.expect("read"), text);
    }
}

#[test]
fn pins_round_trip_and_reject_a_bad_entry() {
    let keyed = Pin {
        key: Some("k1".to_owned()),
        ..pin("prebuilt-llvm_runtimes-1", &[("macos_aarch64", "s3")])
    };
    let pins = pin_file(
        [
            (
                "deadnix".to_owned(),
                pin(
                    "prebuilt-deadnix-1",
                    &[("linux_x86_64", "s1"), ("macos_arm64", "s2")],
                ),
            ),
            ("llvm_runtimes".to_owned(), keyed),
        ]
        .into(),
    );
    let text = render_pins(&pins);
    assert_eq!(parse_pins(&text).expect("parse"), pins);
    assert!(text.ends_with("}\n"));
    for bad in [
        "[]",
        r#"{"tools": {}}"#,
        r#"{"urls": []}"#,
        r#"{"tools": {}, "urls": [1]}"#,
        r#"{"tools": {"a": {"release": 1, "sha256": {}}}, "urls": []}"#,
        r#"{"tools": {"a": {"release": "r", "sha256": {"k": 1}}}, "urls": []}"#,
        r#"{"tools": {"a": {"inputs_sha256": 1, "release": "r", "sha256": {}}}, "urls": []}"#,
        r#"{"tools": {"a": {"key": "k", "release": "r", "sha256": {}}}, "urls": []}"#,
    ] {
        assert!(parse_pins(bad).is_err(), "{bad}");
    }
}

#[test]
fn an_unpublished_file_is_listed_until_a_pin_has_it() {
    let listed = [(
        "deadnix".to_owned(),
        [
            ("linux_arm64".to_owned(), 7),
            ("linux_x86_64".to_owned(), 7),
        ]
        .into(),
    )]
    .into();
    let mut pins = PinFile {
        unpublished: listed,
        ..pin_file(Pins::new())
    };
    assert_eq!(parse_pins(&render_pins(&pins)).expect("parse"), pins);
    pins.tools = [(
        "deadnix".to_owned(),
        pin("prebuilt-deadnix-1", &[("linux_arm64", "s1")]),
    )]
    .into();
    super::drop_published(&mut pins);
    assert_eq!(
        super::unpublished_files(&pins.unpublished),
        [("deadnix".to_owned(), "linux_x86_64".to_owned())].into()
    );
    pins.tools = [(
        "deadnix".to_owned(),
        pin("prebuilt-deadnix-2", &[("linux_x86_64", "s2")]),
    )]
    .into();
    super::drop_published(&mut pins);
    assert_eq!(pins.unpublished, super::Unpublished::new());
    let bad = r#"{"tools": {}, "unpublished": {"a": {"k": "7"}}, "urls": []}"#;
    assert!(parse_pins(bad).is_err(), "{bad}");
}

#[test]
fn the_registry_names_each_prebuilt_asset_once() {
    let assets = parse_registry(super::REGISTRY).expect("registry");
    let unique: BTreeMap<&str, &Asset> = assets
        .iter()
        .map(|asset| (asset.name.as_str(), asset))
        .collect();
    assert_ne!(assets, []);
    assert_eq!(unique.len(), assets.len());
    assert_eq!(
        parse_registry("deadnix linux_x86_64\n"),
        Err("registry: bad line \"deadnix linux_x86_64\"".to_owned())
    );
}

fn pin_file(tools: Pins) -> PinFile {
    PinFile {
        tools,
        unpublished: super::Unpublished::new(),
        urls: vec![
            "https://b/{release}/{asset}".to_owned(),
            "https://a/{release}/{asset}".to_owned(),
        ],
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    dx_test_git::pin_git();
    let mut command = super::git(dir, args);
    let _configured: &mut Command = command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join("none"));
    checked(command).unwrap_or_else(|err| panic!("git {args:?}: {err}"))
}

fn checkout_of_a_moved_branch(scratch: &Path, later: (&str, &str)) -> (PathBuf, PathBuf) {
    let origin = scratch.join("origin.git");
    let work = scratch.join("work");
    std::fs::create_dir_all(&work).expect("mkdir");
    dx_test_git::init_bare(&origin, scratch);
    dx_test_git::init_main(&work, scratch);
    drop(git(
        &work,
        &["remote", "add", "origin", &origin.display().to_string()],
    ));
    for (subject, (file, text)) in [("base", (super::PINS, "{}\n")), ("later", later)] {
        write_file(&work, file, text);
        drop(git(&work, &["add", "."]));
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let commit = ["commit", "--quiet", "-m", subject];
        drop(git(&work, &[&identity[..], &commit].concat()));
    }
    drop(git(
        &work,
        &["push", "--quiet", "origin", "HEAD:refs/heads/topic"],
    ));
    drop(git(&work, &["checkout", "--quiet", "--detach", "HEAD~1"]));
    (origin, work)
}

fn topic(origin: &Path) -> (String, String) {
    (
        git(origin, &["show", &format!("topic:{}", super::PINS)]),
        git(origin, &["log", "--format=%s", "topic"]),
    )
}

#[test]
fn push_commits_changed_pins_on_top_of_the_moved_branch_and_nothing_otherwise() {
    let scratch = tempdir("release-push");
    let (origin, work) = checkout_of_a_moved_branch(scratch.path(), ("later.txt", "later\n"));
    let unchanged = push(&work, "topic");
    write_file(&work, super::PINS, "{\"a\": {}}\n");
    let changed = push(&work, "topic");
    assert_eq!(unchanged, Ok(false));
    assert_eq!(changed, Ok(true));
    let (pins, subjects) = topic(&origin);
    assert_eq!(pins, "{\"a\": {}}\n");
    assert_eq!(
        subjects,
        format!("{}\nlater\nbase\n", super::COMMIT_MESSAGE)
    );
}

#[test]
fn push_fails_and_keeps_the_pins_the_branch_changed_meanwhile() {
    let scratch = tempdir("release-push-conflict");
    let theirs = "{\"b\": {}}\n";
    let (origin, work) = checkout_of_a_moved_branch(scratch.path(), (super::PINS, theirs));
    write_file(&work, super::PINS, "{\"a\": {}}\n");
    drop(push(&work, "topic").expect_err("conflicting pins"));
    assert_eq!(
        topic(&origin),
        (theirs.to_owned(), "later\nbase\n".to_owned())
    );
}
