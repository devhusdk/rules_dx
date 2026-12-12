use crate::github::Created;
use crate::github::Forge;
use crate::github::OpenPr;
use crate::patch_drop::PatchDrops;
use crate::update_pr::Rules;
use crate::update_pr::Tools;
use dx_adopt::dependency_sets::Ecosystem;
use dx_error::DxError;
use dx_update::discover::Candidate;
use dx_update::discover::Registry;
use dx_update::policy::Level;
use dx_update::pr::GroupPlan;
use dx_update::pr::Item;
use dx_update::pr::Scope;
use dx_update::pr::plan;
use std::fs;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;

struct Recorder {
    fail: Option<(String, String)>,
    listing: serde_json::Value,
    log: PathBuf,
}

impl Recorder {
    fn record(&self, sub: &str, line: &str) -> Result<(), DxError> {
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .map_err(|error| DxError::from_io("cannot open pr log", &error))?;
        writeln!(log, "{line}").map_err(|error| DxError::from_io("cannot write pr log", &error))?;
        match self.fail {
            Some((ref failing, ref message)) if failing == sub => Err(DxError::failure(message)),
            Some(_) | None => Ok(()),
        }
    }
}

impl Forge for Recorder {
    fn close(&self, number: u64, head: &str, comment: &str) -> Result<(), DxError> {
        self.record(
            "close",
            &format!("pr close {number} --delete-branch {head} --comment {comment}"),
        )
    }

    fn create(&self, base: &str, head: &str, title: &str, body: &str) -> Result<Created, DxError> {
        self.record(
            "create",
            &format!("pr create --base {base} --head {head} --title {title} --body {body}"),
        )?;
        Ok(Created {
            number: 9,
            url: "https://example.com/pr/9".to_owned(),
        })
    }

    fn edit(&self, number: u64, title: &str, body: &str) -> Result<(), DxError> {
        self.record(
            "edit",
            &format!("pr edit {number} --title {title} --body {body}"),
        )
    }

    fn list_open(&self, base: &str) -> Result<Vec<OpenPr>, DxError> {
        self.record("list", &format!("pr list --state open --base {base}"))?;
        Ok(self
            .listing
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|pr| {
                Some(OpenPr {
                    number: pr.get("number")?.as_u64()?,
                    head: pr.get("headRefName")?.as_str()?.to_owned(),
                    cross_repository: pr
                        .get("isCrossRepository")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect())
    }

    fn set_auto_merge(&self, number: u64, on: bool) -> Result<(), DxError> {
        let flags = if on {
            "--auto --squash"
        } else {
            "--disable-auto"
        };
        self.record("merge", &format!("pr merge {number} {flags}"))
    }

    fn tag_listing(&self, repo: &str) -> Result<String, DxError> {
        self.record("tags", &format!("ls-remote --tags {repo}"))
            .map(|()| String::new())
    }
}

pub(super) struct Fixture {
    _dir: dx_test_scratch::TempDir,
    pub(super) argv: PathBuf,
    pub(super) origin: PathBuf,
    pub(super) tools: Tools,
    pub(super) work: PathBuf,
}

pub(super) fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

pub(super) fn fixture(list_output: &str) -> Fixture {
    fixture_with_hook(list_output, None)
}

pub(super) fn fixture_with_hook(list_output: &str, hook: Option<&str>) -> Fixture {
    fixture_failing(list_output, hook, None)
}

pub(super) fn fixture_failing(
    list_output: &str,
    hook: Option<&str>,
    fail: Option<(&str, &str)>,
) -> Fixture {
    let base = dx_testing::cached_tree("dx-exec-update-test-update-pr-base", |root| {
        let origin = root.join("origin.git");
        let work = root.join("work");
        fs::create_dir_all(&work).expect("mkdir");
        dx_test_scratch::init_bare(&origin, root);
        dx_test_scratch::init_main(&work, &work);
        fs::write(work.join(Ecosystem::Cargo.lockfile()), "a\n").expect("write");
        drop(dx_test_scratch::git_ok(&work, &work, &["add", "-A"]));
        drop(dx_test_scratch::git_ok(
            &work,
            &work,
            &["commit", "-q", "-m", "init"],
        ));
        drop(dx_test_scratch::git_ok(
            &work,
            &work,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        ));
        drop(dx_test_scratch::git_ok(
            &work,
            &work,
            &["push", "-q", "origin", "main"],
        ));
    });
    let dir = dx_test_scratch::tempdir("dx-exec-update-test-update-pr-");
    dx_testing::copy_tree(base, dir.path());
    let origin = dir.path().join("origin.git");
    let work = dir.path().join("work");
    drop(dx_test_scratch::git_ok(
        &work,
        &work,
        &[
            "remote",
            "set-url",
            "origin",
            origin.to_str().expect("utf8"),
        ],
    ));
    if let Some(message) = hook {
        let stub = dx_testing::stub_tool(&origin.join("hooks"), "reject-ref");
        let path = origin.join("hooks/pre-receive");
        dx_testing::executable_script(
            &path,
            &format!(
                "#!/bin/sh\nexec '{}' refs/heads/dx-update/github-actions '{message}'\n",
                dx_path::posix(&stub)
            ),
        );
    }
    let argv = dir.path().join("gh-argv");
    let forge = Recorder {
        log: argv.clone(),
        listing: serde_json::from_str(list_output).expect("listing"),
        fail: fail.map(|(sub, message)| (sub.to_owned(), message.to_owned())),
    };
    Fixture {
        tools: Tools {
            git: PathBuf::from("git"),
            forge: Box::new(forge),
        },
        _dir: dir,
        work,
        origin,
        argv,
    }
}

pub(super) fn plans() -> Vec<GroupPlan> {
    plan(
        &[Item {
            candidate: Candidate {
                set: "cargo".into(),
                package: "serde".into(),
                current: "1.0.0".into(),
                latest: "2.0.0".into(),
                published: None,
                prerelease: false,
                repo: None,
                tags: None,
            },
            registry: Registry::Crates,
            untagged: false,
        }],
        &[],
    )
}

pub(super) fn scope() -> Scope {
    Scope::new(vec!["cargo".into(), "npm".into()])
}

pub(super) fn rules() -> Rules {
    Rules {
        automerge: Some(Level::Patch),
        max_prs: 5,
        patches: PatchDrops::default(),
    }
}

pub(super) fn plans_to(latest: &str) -> Vec<GroupPlan> {
    let mut got = plans();
    got[0].items[0].candidate.latest = latest.into();
    got
}

pub(super) fn editing(
    work: PathBuf,
    fail: Option<&'static str>,
) -> impl FnMut(&[String]) -> Result<(), DxError> {
    move |words: &[String]| {
        if fail == Some(words[0].as_str()) {
            return Err(DxError::failure(format!("{} failed", words[0])));
        }
        if words.contains(&"--apply".to_owned()) && words.len() >= 3 {
            fs::write(work.join(Ecosystem::Cargo.lockfile()), "a\nb\n")
                .map_err(|error_value| DxError::from_io(error_value.to_string(), &error_value))?;
        }
        Ok(())
    }
}

pub(super) fn editing_version(work: PathBuf) -> impl FnMut(&[String]) -> Result<(), DxError> {
    move |words: &[String]| {
        if words.len() == 4 && words[3] == "--apply" {
            fs::write(
                work.join(Ecosystem::Cargo.lockfile()),
                format!("a\n{}\n", words[2]),
            )
            .map_err(|error_value| DxError::from_io(error_value.to_string(), &error_value))?;
        }
        Ok(())
    }
}
