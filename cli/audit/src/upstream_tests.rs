use std::sync::Mutex;

use serde_json::json;

use super::*;

const TAGGED: &str = "https://github.com/acme/tagged";
const PAGED: &str = "https://github.com/acme/paged";
const BARE: &str = "https://github.com/acme/bare";
const QUIET: &str = "https://github.com/acme/quiet";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

struct Fake {
    asked: Mutex<Vec<String>>,
    sources: BTreeMap<String, String>,
}

impl Fake {
    fn new() -> Self {
        Self {
            asked: Mutex::new(Vec::new()),
            sources: BTreeMap::new(),
        }
    }

    fn registry(&mut self, name: &str, version: &str, source: &Value) -> Candidate {
        let text = source.to_string();
        let digest = dx_digest::sha256_hex(text.as_bytes());
        let _previous = self.sources.insert(
            format!("{BAZEL_REGISTRY}/modules/{name}/{version}/source.json"),
            text,
        );
        candidate(
            name,
            version,
            Origin::Registry {
                registry: BAZEL_REGISTRY.to_owned(),
                digest,
            },
        )
    }

    fn answer(&self, url: &str, body: Option<&[u8]>) -> Result<Vec<u8>, String> {
        self.asked
            .lock()
            .map_err(|error| error.to_string())?
            .push(url.to_owned());
        if let Some(source) = self.sources.get(url) {
            return Ok(source.clone().into_bytes());
        }
        if let Some(body) = body {
            let request: Value = serde_json::from_slice(body).map_err(|error| error.to_string())?;
            let results: Vec<Value> = request["queries"]
                .as_array()
                .ok_or("no queries")?
                .iter()
                .map(batch_result)
                .collect();
            return Ok(json!({ "results": results }).to_string().into_bytes());
        }
        let id = url
            .strip_prefix("https://api.osv.dev/v1/vulns/")
            .ok_or_else(|| format!("unexpected {url}"))?;
        Ok(record(id).to_string().into_bytes())
    }
}

fn batch_result(query: &Value) -> Value {
    let hits = |ids: &[&str]| -> Vec<Value> {
        ids.iter()
            .map(|id| json!({"id": id, "modified": "2026-01-01T00:00:00Z"}))
            .collect()
    };
    let repository = query["package"]["name"].as_str();
    match (
        repository,
        query["version"].as_str(),
        query["commit"].as_str(),
    ) {
        (Some(TAGGED | BARE | PAGED), None, None) => json!({"vulns": hits(&[
            if repository == Some(BARE) { "OSV-BARE" } else { "OSV-1" },
        ])}),
        (Some(TAGGED), Some("v1.2.0"), None) => {
            json!({"vulns": hits(&["CVE-2026-1", "OSV-1", "OSV-GONE"])})
        }
        (Some(PAGED), Some("2.0.0"), None) if query["page_token"].is_null() => {
            json!({"vulns": hits(&["OSV-1"]), "next_page_token": "more"})
        }
        (Some(PAGED), Some("2.0.0"), None) | (None, None, Some(COMMIT)) => {
            json!({"vulns": hits(&["OSV-2"])})
        }
        _ => json!({}),
    }
}

fn record(id: &str) -> Value {
    let versions = if id == "OSV-BARE" {
        json!([])
    } else {
        json!(["v1.2.0"])
    };
    let mut record = json!({
        "schema_version": "1.6.0",
        "id": id,
        "modified": "2026-01-01T00:00:00Z",
        "affected": [{
            "versions": versions,
            "ranges": [{
                "type": "SEMVER",
                "events": [{"introduced": "0"}, {"fixed": "9.0.0"}],
            }],
        }],
    });
    if id == "OSV-1" {
        record["aliases"] = json!(["CVE-2026-1"]);
    }
    if id == "OSV-GONE" {
        record["withdrawn"] = json!("2026-02-01T00:00:00Z");
    }
    record
}

fn candidate(name: &str, version: &str, origin: Origin) -> Candidate {
    Candidate {
        location: None,
        name: name.to_owned(),
        origin,
        patched: false,
        version: version.to_owned(),
    }
}

fn archive(name: &str, url: &str) -> Candidate {
    candidate(
        name,
        "1",
        Origin::Archive {
            url: url.to_owned(),
            strip_prefix: None,
        },
    )
}

fn check(
    fake: &Fake,
    workspace: &std::path::Path,
    base: Option<&str>,
    offline: bool,
    candidates: &[Candidate],
) -> Result<Upstream, AdvisoryLoadError> {
    let ask = |url: &str, body: Option<&[u8]>| fake.answer(url, body);
    Lookup {
        ask: &ask,
        base,
        is_mirror: &|registry| registry == "https://mirror.example",
        label: "bazel",
        offline,
        set: "bazel",
        workspace,
    }
    .check(candidates)
}

fn found(upstream: &Upstream) -> Vec<(&str, &str)> {
    upstream
        .advisories
        .iter()
        .map(|advisory| (advisory.package.as_str(), advisory.id.as_str()))
        .collect()
}

fn mixed(fake: &mut Fake) -> Vec<Candidate> {
    let release = |repository: &str, tag: &str| json!({"url": format!("{repository}/releases/download/{tag}/source.tar.gz")});
    let mut candidates = vec![
        fake.registry("tagged", "1.2.0.bcr.1", &release(TAGGED, "v1.2.0")),
        fake.registry("paged", "2.0.0", &release(PAGED, "2.0.0")),
        fake.registry("bare", "1.0.0", &release(BARE, "v1.0.0")),
        fake.registry("quiet", "1.0.0", &release(QUIET, "v1.0.0")),
        fake.registry(
            "slice",
            "1.0.0",
            &json!({"url": release(TAGGED, "v1.2.0")["url"], "strip_prefix": "tagged-1/src/slice"}),
        ),
        fake.registry("here", "1.0.0", &json!({"type": "local_path", "path": "x"})),
        archive("elsewhere", "https://example.com/elsewhere-1.0.tar.gz"),
        candidate(
            "pinned",
            COMMIT,
            Origin::Commit {
                remote: format!("{TAGGED}.git"),
                commit: COMMIT.to_owned(),
            },
        ),
    ];
    candidates.push(candidate(
        "private",
        "1.0.0",
        Origin::Registry {
            registry: "https://registry.example".to_owned(),
            digest: String::new(),
        },
    ));
    candidates
}

#[test]
fn matches_by_tag_and_commit_and_names_what_it_cannot_check() {
    let mut fake = Fake::new();
    let candidates = mixed(&mut fake);
    let scratch = dx_test_scratch::tempdir("dx-upstream-");

    let upstream = check(&fake, scratch.path(), None, false, &candidates).expect("checked");

    assert_eq!(
        found(&upstream),
        [
            ("tagged", "CVE-2026-1"),
            ("paged", "CVE-2026-1"),
            ("paged", "OSV-2"),
            ("pinned", "OSV-2"),
        ]
    );
    assert_eq!(upstream.advisories[0].fixed, ["9.0.0"]);
    assert_eq!(upstream.advisories[0].versions, "1.2.0.bcr.1");
    assert_eq!(upstream.patched, ["tagged@1.2.0.bcr.1"]);
    let skipped: Vec<(Unmatched, &str)> = upstream
        .unmatched
        .iter()
        .flat_map(|(reason, names)| names.iter().map(|name| (*reason, name.as_str())))
        .collect();
    assert_eq!(
        skipped,
        [
            (Unmatched::Local, "here@1.0.0"),
            (Unmatched::NoAdvisories, "quiet@1.0.0"),
            (Unmatched::NoRepository, "elsewhere@1"),
            (Unmatched::NoVersionList, "bare@1.0.0"),
            (Unmatched::OtherRegistry, "private@1.0.0"),
            (Unmatched::PartOfRepository, "slice@1.0.0"),
        ]
    );
    assert_eq!(upstream.packages.len(), 3);
}

#[test]
fn offline_repeats_the_online_answer_from_the_cache() {
    let mut fake = Fake::new();
    let candidates = mixed(&mut fake);
    let scratch = dx_test_scratch::tempdir("dx-upstream-");
    let online = check(&fake, scratch.path(), None, false, &candidates).expect("online");

    let silent = Fake::new();
    let offline = check(&silent, scratch.path(), None, true, &candidates).expect("offline");
    assert_eq!(found(&offline), found(&online));
    assert_eq!(offline.unmatched, online.unmatched);
    assert_eq!(*silent.asked.lock().expect("lock"), Vec::<String>::new());

    let empty = dx_test_scratch::tempdir("dx-upstream-");
    let error = check(&silent, empty.path(), None, true, &candidates).expect_err("no cache");
    assert!(matches!(error, AdvisoryLoadError::OfflineRequired { .. }));
}

#[test]
fn a_source_file_that_differs_from_the_lock_is_refused() {
    let mut fake = Fake::new();
    let candidates = [fake.registry("tagged", "1.2.0", &json!({"url": TAGGED}))];
    for source in fake.sources.values_mut() {
        source.push(' ');
    }
    let scratch = dx_test_scratch::tempdir("dx-upstream-");

    let error = check(&fake, scratch.path(), None, false, &candidates).expect_err("differs");

    assert!(matches!(error, AdvisoryLoadError::Parse { .. }));
}

#[test]
fn a_file_mirror_checks_nothing_and_says_so() {
    let fake = Fake::new();
    let candidates = [archive("tagged", &format!("{TAGGED}/archive/v1.2.0.zip"))];
    let scratch = dx_test_scratch::tempdir("dx-upstream-");

    let upstream = check(
        &fake,
        scratch.path(),
        Some("file:///mirror"),
        false,
        &candidates,
    )
    .expect("skipped");

    assert_eq!(upstream.packages, []);
    assert_eq!(
        upstream.unmatched.get(&Unmatched::AdvisoryMirror),
        Some(&vec!["tagged@1".to_owned()])
    );
}

#[test]
fn source_urls_name_a_repository_and_a_tag_or_commit() {
    let tag = |repository: &str, tag: &str| {
        Ok(Reference::Tag {
            repository: repository.to_owned(),
            tag: tag.to_owned(),
        })
    };
    let cases = [
        (
            "https://github.com/curl/curl/releases/download/curl-8_4_0/curl-8.4.0.tar.gz",
            "8.4.0",
            tag("https://github.com/curl/curl", "curl-8_4_0"),
        ),
        (
            "https://mirror.bazel.build/github.com/madler/zlib/archive/refs/tags/v1.3.tar.gz",
            "1.3",
            tag("https://github.com/madler/zlib", "v1.3"),
        ),
        (
            "https://gitlab.com/group/project/-/archive/v2.0/project-v2.0.tar.bz2",
            "2.0",
            tag("https://gitlab.com/group/project", "v2.0"),
        ),
        (
            "https://sqlite.org/2022/sqlite-amalgamation-3400000.zip",
            "3.40.0.bcr.2",
            tag("https://github.com/sqlite/sqlite", "3.40.0"),
        ),
        (
            "https://github.com/libsdl-org/libtiff/archive/refs/tags/v4.5.0.zip",
            "4.5.0",
            tag("https://gitlab.com/libtiff/libtiff", "4.5.0"),
        ),
        (
            "https://github.com/a/b/archive/main.tar.gz",
            "1.0",
            Err(Unmatched::NoVersion),
        ),
        (
            "https://example.com/b-1.0.tar.gz",
            "1.0",
            Err(Unmatched::NoRepository),
        ),
    ];
    for (url, version, expected) in cases {
        assert_eq!(at_version(url, None, version), expected, "{url}");
    }
    assert_eq!(
        at_url("https://sqlite.org/2022/sqlite.zip", None),
        Err(Unmatched::NoVersion)
    );
    assert_eq!(
        Reference::tag("git@github.com:a/b.git", "v1"),
        tag("https://github.com/a/b", "v1")
    );
}

#[test]
fn a_dx_lock_names_each_package_by_its_url() {
    let url = format!("{TAGGED}/archive/refs/tags/v1.2.0.tar.gz");
    let lock = json!({
        "packages": [{"name": "zlib", "version": "1.3", "archives": [{"urls": [url]}]}],
    });

    let candidates = dx_lock_candidates(&lock.to_string()).expect("read");

    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].name, "zlib");
    assert_eq!(candidates[0].location.as_deref(), Some(url.as_str()));
}
