use super::{
    Asset, Built, GitHub, Pin, PinFile, Pins, Release, Releases, built, built_for, checked,
    distdir, parse_pins, parse_registry, pin_texts, prune, publish, push, release_name,
    render_pins, upload, verify,
};
use dx_test_scratch::{tempdir, write_file};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
struct Fake {
    calls: Vec<String>,
    open: Vec<String>,
    releases: Releases,
}

fn names(files: &[PathBuf]) -> String {
    files
        .iter()
        .map(|file| super::file_name(file))
        .collect::<Vec<_>>()
        .join(" ")
}

impl GitHub for Fake {
    fn releases(&mut self) -> Result<Releases, String> {
        self.calls.push("releases".to_owned());
        Ok(self.releases.clone())
    }

    fn create(&mut self, tag: &str, notes: &str, files: &[PathBuf]) -> Result<(), String> {
        self.calls
            .push(format!("create {tag} [{notes}] {}", names(files)));
        Ok(())
    }

    fn upload(&mut self, tag: &str, files: &[PathBuf]) -> Result<(), String> {
        self.calls.push(format!("upload {tag} {}", names(files)));
        Ok(())
    }

    fn publish(&mut self, tag: &str, target: &str) -> Result<(), String> {
        self.calls.push(format!("publish {tag} {target}"));
        Ok(())
    }

    fn download(&mut self, tag: &str, names: &[String], _dir: &Path) -> Result<(), String> {
        self.calls
            .push(format!("download {tag} {}", names.join(" ")));
        Ok(())
    }

    fn delete(&mut self, tag: &str) -> Result<(), String> {
        self.calls.push(format!("delete {tag}"));
        Ok(())
    }

    fn open_pins(&mut self) -> Result<Vec<String>, String> {
        Ok(self.open.clone())
    }
}

const REGISTRY: &str = "deadnix linux_x86_64 dx-deadnix-linux-x86_64\ndeadnix macos_arm64 dx-deadnix-macos-arm64\nmaven_resolver any dx-maven-resolver-any.jar\n";

fn registry() -> Vec<Asset> {
    parse_registry(REGISTRY).expect("registry")
}

fn write_asset(dir: &Path, name: &str, bytes: &str, manifest: &str) {
    write_file(dir, name, bytes);
    write_file(dir, &format!("{name}.SOURCE"), manifest);
    write_file(dir, &format!("{name}.source.tar.gz"), "sources");
    write_file(dir, &format!("{name}.licenses.tar.gz"), "texts");
}

fn write_all(dir: &Path, deadnix: &str) {
    write_asset(dir, "dx-deadnix-linux-x86_64", deadnix, "repo rules_dx\n");
    write_asset(dir, "dx-deadnix-macos-arm64", "mac", "repo rules_dx\n");
    write_asset(dir, "dx-maven-resolver-any.jar", "jar", "repo rules_dx\n");
}

fn release(draft: bool, body: &str, assets: &[&str]) -> Release {
    Release {
        assets: assets.iter().map(|name| (*name).to_owned()).collect(),
        body: body.to_owned(),
        draft,
    }
}

fn pin(release: &str, shas: &[(&str, &str)]) -> Pin {
    Pin {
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

#[test]
fn upload_changes_no_release_that_already_holds_every_built_file() {
    let dir = tempdir("release-same");
    let built = built_from(dir.path());
    let mut gh = Fake::default();
    for (tool, pin) in &built.pins {
        let files = names(&built.files[tool]);
        let assets: Vec<&str> = files.split(' ').collect();
        drop(
            gh.releases
                .insert(pin.release.clone(), release(false, "", &assets)),
        );
    }
    upload(&mut gh, &built, "notes").expect("upload");
    assert_eq!(gh.calls, ["releases"]);
}

#[test]
fn upload_creates_a_missing_release_and_fills_one_that_lacks_assets() {
    let dir = tempdir("release-new");
    let built = built_from(dir.path());
    let deadnix = built.pins["deadnix"].release.clone();
    let maven = built.pins["maven_resolver"].release.clone();
    let mut gh = Fake::default();
    drop(gh.releases.insert(
        maven.clone(),
        release(
            true,
            "",
            &[
                "dx-maven-resolver-any.jar",
                "dx-maven-resolver-any.jar.SOURCE",
            ],
        ),
    ));
    upload(&mut gh, &built, &built_for("topic")).expect("upload");
    assert_eq!(
        gh.calls,
        [
            "releases".to_owned(),
            format!(
                "create {deadnix} [{}] dx-deadnix-linux-x86_64 dx-deadnix-linux-x86_64.SOURCE dx-deadnix-linux-x86_64.source.tar.gz dx-deadnix-linux-x86_64.licenses.tar.gz dx-deadnix-macos-arm64 dx-deadnix-macos-arm64.SOURCE dx-deadnix-macos-arm64.source.tar.gz dx-deadnix-macos-arm64.licenses.tar.gz",
                built_for("topic")
            ),
            format!(
                "upload {maven} dx-maven-resolver-any.jar.source.tar.gz dx-maven-resolver-any.jar.licenses.tar.gz"
            ),
        ]
    );
}

#[test]
fn publish_publishes_the_pinned_drafts_and_fails_on_a_missing_release() {
    let pins: Pins = [
        ("a".to_owned(), pin("prebuilt-a-1", &[])),
        ("b".to_owned(), pin("prebuilt-b-1", &[])),
    ]
    .into();
    let mut gh = Fake::default();
    drop(
        gh.releases
            .insert("prebuilt-a-1".to_owned(), release(true, "", &[])),
    );
    drop(
        gh.releases
            .insert("prebuilt-b-1".to_owned(), release(false, "", &[])),
    );
    assert_eq!(
        publish(&mut gh, &pins, "abc").expect("publish"),
        ["prebuilt-a-1"]
    );
    assert_eq!(gh.calls, ["releases", "publish prebuilt-a-1 abc"]);
    drop(gh.releases.remove("prebuilt-b-1"));
    let error = publish(&mut gh, &pins, "abc").expect_err("missing");
    assert!(
        error.contains("prebuilt-b-1, which does not exist"),
        "{error}"
    );
}

#[test]
fn distdir_downloads_the_pinned_binaries_of_drafts_only() {
    let pins: Pins = [
        (
            "deadnix".to_owned(),
            pin(
                "prebuilt-deadnix-1",
                &[("linux_x86_64", "s"), ("macos_arm64", "s")],
            ),
        ),
        (
            "maven_resolver".to_owned(),
            pin("prebuilt-maven_resolver-1", &[("any", "s")]),
        ),
    ]
    .into();
    let mut gh = Fake::default();
    drop(
        gh.releases
            .insert("prebuilt-deadnix-1".to_owned(), release(true, "", &[])),
    );
    drop(gh.releases.insert(
        "prebuilt-maven_resolver-1".to_owned(),
        release(false, "", &[]),
    ));
    let downloaded = distdir(&mut gh, &registry(), &pins, Path::new("d")).expect("distdir");
    assert_eq!(downloaded, ["prebuilt-deadnix-1"]);
    assert_eq!(
        gh.calls,
        [
            "releases",
            "download prebuilt-deadnix-1 dx-deadnix-linux-x86_64 dx-deadnix-macos-arm64"
        ]
    );
    drop(gh.releases.remove("prebuilt-deadnix-1"));
    let error = distdir(&mut gh, &registry(), &pins, Path::new("d")).expect_err("unseen");
    assert!(
        error.contains("prebuilt-deadnix-1, which this token cannot see"),
        "{error}"
    );
    let mut idle = Fake::default();
    assert_eq!(
        distdir(&mut idle, &registry(), &Pins::new(), Path::new("d")).expect("empty"),
        Vec::<String>::new()
    );
    assert_eq!(idle.calls, Vec::<String>::new());
}

#[test]
fn prune_deletes_the_drafts_of_the_closed_branch_that_no_open_branch_pins() {
    let mut gh = Fake::default();
    let mine = built_for("topic");
    for (tag, draft, body) in [
        ("prebuilt-a-1", true, mine.as_str()),
        ("prebuilt-a-2", true, mine.as_str()),
        ("prebuilt-a-3", false, mine.as_str()),
        ("prebuilt-a-4", true, &built_for("topic-2")),
        ("prebuilt-a-5", true, &built_for("main")),
    ] {
        drop(
            gh.releases
                .insert(tag.to_owned(), release(draft, body, &[])),
        );
    }
    gh.open = vec![
        render_pins(&pin_file(
            [("a".to_owned(), pin("prebuilt-a-2", &[]))].into(),
        )),
        render_pins(&pin_file(Pins::new())),
    ];
    assert_eq!(prune(&mut gh, &mine).expect("prune"), ["prebuilt-a-1"]);
    assert_eq!(gh.calls, ["releases", "delete prebuilt-a-1"]);
    gh.open = vec!["[]".to_owned()];
    drop(prune(&mut gh, &mine).expect_err("a pins file without tools"));
}

#[test]
fn a_ref_without_a_pins_file_pins_nothing() {
    assert_eq!(
        pin_texts(r#"{"pins0": {"text": "{}\n"}, "pins1": null}"#),
        Ok(vec!["{}\n".to_owned()])
    );
    drop(pin_texts(r#"{"pins0": {}}"#).expect_err("a ref without its text"));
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
        r#"{"tools": {"a": {"key": 1, "release": "r", "sha256": {}}}, "urls": []}"#,
    ] {
        assert!(parse_pins(bad).is_err(), "{bad}");
    }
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
    drop(git(scratch, &["init", "--quiet", "--bare", "origin.git"]));
    drop(git(&work, &["init", "--quiet"]));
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
