use crate::github::Created;
use crate::github::Forge;
use crate::github::OpenPr;
use crate::patch_drop::PatchDrops;
use crate::update_pr::Rules;
use crate::update_pr::Tools;
use alloc::rc::Rc;
use core::cell::Cell;
use core::cell::RefCell;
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
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ForgeCall {
    Close {
        number: u64,
        head: String,
        comment: String,
    },
    Create {
        base: String,
        head: String,
        title: String,
        body: String,
    },
    Edit {
        number: u64,
        title: String,
        body: String,
    },
    ListOpen {
        base: String,
    },
    RequiresCheck {
        branch: String,
    },
    SetAutoMerge {
        number: u64,
        on: bool,
    },
    TagListing {
        repo: String,
    },
}

struct Recorder {
    calls: Rc<RefCell<Vec<ForgeCall>>>,
    fail: Option<(String, String)>,
    open: RefCell<Vec<OpenPr>>,
    requires_check: Rc<Cell<bool>>,
}

impl Recorder {
    fn record(&self, sub: &str, call: ForgeCall) -> Result<(), DxError> {
        self.calls.borrow_mut().push(call);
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
            ForgeCall::Close {
                number,
                head: head.to_owned(),
                comment: comment.to_owned(),
            },
        )
    }

    fn create(&self, base: &str, head: &str, title: &str, body: &str) -> Result<Created, DxError> {
        self.record(
            "create",
            ForgeCall::Create {
                base: base.to_owned(),
                head: head.to_owned(),
                title: title.to_owned(),
                body: body.to_owned(),
            },
        )?;
        Ok(Created {
            number: 9,
            url: "https://example.com/pr/9".to_owned(),
        })
    }

    fn edit(&self, number: u64, title: &str, body: &str) -> Result<(), DxError> {
        self.record(
            "edit",
            ForgeCall::Edit {
                number,
                title: title.to_owned(),
                body: body.to_owned(),
            },
        )?;
        for pr in self.open.borrow_mut().iter_mut() {
            if pr.number == number {
                body.clone_into(&mut pr.body);
                title.clone_into(&mut pr.title);
            }
        }
        Ok(())
    }

    fn list_open(&self, base: &str) -> Result<Vec<OpenPr>, DxError> {
        self.record(
            "list",
            ForgeCall::ListOpen {
                base: base.to_owned(),
            },
        )?;
        Ok(self.open.borrow().clone())
    }

    fn requires_check(&self, branch: &str) -> Result<bool, DxError> {
        self.record(
            "checks",
            ForgeCall::RequiresCheck {
                branch: branch.to_owned(),
            },
        )
        .map(|()| self.requires_check.get())
    }

    fn set_auto_merge(&self, number: u64, on: bool) -> Result<(), DxError> {
        self.record("merge", ForgeCall::SetAutoMerge { number, on })
    }

    fn tag_listing(&self, repo: &str) -> Result<String, DxError> {
        self.record(
            "tags",
            ForgeCall::TagListing {
                repo: repo.to_owned(),
            },
        )
        .map(|()| String::new())
    }
}

pub(super) struct Fixture {
    _dir: Option<dx_test_scratch::TempDir>,
    calls: Rc<RefCell<Vec<ForgeCall>>>,
    pub(super) origin: PathBuf,
    pub(super) requires_check: Rc<Cell<bool>>,
    pub(super) tools: Tools,
    pub(super) work: PathBuf,
}

pub(super) fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

fn configure(git_dir: &Path, section: &str) {
    let path = git_dir.join("config");
    let config = fs::read_to_string(&path).expect("git config");
    fs::write(path, format!("{config}{section}")).expect("git config");
}

fn empty_repository() -> &'static Path {
    dx_testing::cached_tree("dx-exec-update-test-update-pr-empty", |root| {
        dx_test_git::init_main(root, root);
        configure(
            &root.join(".git"),
            "[core]\n\tautocrlf = false\n[maintenance]\n\tauto = false\n",
        );
    })
}

fn commit_and_publish(repository: &Path, work: &Path, origin: &Path) {
    let git_dir = work.join(".git");
    dx_testing::copy_tree(&repository.join(".git"), &git_dir);
    dx_test_git::commit_all(work, work, "init");
    dx_testing::copy_tree(&git_dir, origin);
    configure(origin, "[core]\n\tbare = true\n");
    let tracking = git_dir.join("refs/remotes/origin");
    fs::create_dir_all(&tracking).expect("tracking dir");
    let _bytes: u64 =
        fs::copy(git_dir.join("refs/heads/main"), tracking.join("main")).expect("tracking ref");
}

fn set_origin(work: &Path, origin: &Path) {
    configure(
        &work.join(".git"),
        &format!(
            "[remote \"origin\"]\n\turl = \"{}\"\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
            dx_path::posix(origin)
        ),
    );
}

pub(super) fn publish_main(work: &Path, origin: &Path) {
    commit_and_publish(empty_repository(), work, origin);
    set_origin(work, origin);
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
    let repository = empty_repository();
    let base = dx_testing::cached_tree("dx-exec-update-test-update-pr-base", |root| {
        let work = root.join("work");
        fs::create_dir_all(&work).expect("mkdir");
        fs::write(work.join(Ecosystem::Cargo.lockfile()), "a\n").expect("write");
        commit_and_publish(repository, &work, &root.join("origin.git"));
    });
    let dir = dx_test_scratch::tempdir("dx-exec-update-test-update-pr-");
    dx_testing::copy_tree(base, dir.path());
    let origin = dir.path().join("origin.git");
    let work = dir.path().join("work");
    set_origin(&work, &origin);
    if let Some(message) = hook {
        let hooks = origin.join("hooks");
        fs::create_dir_all(&hooks).expect("hooks dir");
        let stub = dx_testing::stub_tool(&hooks, "reject-ref");
        let path = hooks.join("pre-receive");
        dx_testing::executable_script(
            &path,
            &format!(
                "#!/bin/sh\nexec '{}' refs/heads/dx-update/github-actions '{message}'\n",
                dx_path::posix(&stub)
            ),
        );
    }
    Fixture {
        _dir: Some(dir),
        ..fixture_at(work, origin, list_output, fail)
    }
}

pub(super) fn fixture_at(
    work: PathBuf,
    origin: PathBuf,
    list_output: &str,
    fail: Option<(&str, &str)>,
) -> Fixture {
    let calls = Rc::default();
    let requires_check = Rc::new(Cell::new(true));
    let forge = Recorder {
        calls: Rc::clone(&calls),
        open: RefCell::new(open_prs(list_output)),
        fail: fail.map(|(sub, message)| (sub.to_owned(), message.to_owned())),
        requires_check: Rc::clone(&requires_check),
    };
    Fixture {
        tools: Tools {
            git: dx_test_git::git_program().to_path_buf(),
            forge: Box::new(forge),
        },
        _dir: None,
        work,
        origin,
        calls,
        requires_check,
    }
}

fn open_prs(listing: &str) -> Vec<OpenPr> {
    let listed: Vec<serde_json::Value> = serde_json::from_str(listing).expect("listing");
    listed
        .iter()
        .map(|pr| OpenPr {
            body: String::new(),
            cross_repository: pr["isCrossRepository"] == true,
            head: pr["headRefName"].as_str().expect("head").to_owned(),
            number: pr["number"].as_u64().expect("number"),
            title: String::new(),
        })
        .collect()
}

impl Fixture {
    pub(super) fn calls(&self) -> Vec<ForgeCall> {
        self.calls.borrow().clone()
    }

    pub(super) fn closed(&self) -> Vec<u64> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                ForgeCall::Close { number, .. } => Some(number),
                _ => None,
            })
            .collect()
    }

    pub(super) fn created(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                ForgeCall::Create { head, .. } => Some(head),
                _ => None,
            })
            .collect()
    }

    pub(super) fn edited(&self) -> Vec<(u64, String)> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                ForgeCall::Edit { number, body, .. } => Some((number, body)),
                _ => None,
            })
            .collect()
    }

    pub(super) fn listed(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                ForgeCall::ListOpen { base } => Some(base),
                _ => None,
            })
            .collect()
    }

    pub(super) fn merges(&self) -> Vec<(u64, bool)> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                ForgeCall::SetAutoMerge { number, on } => Some((number, on)),
                _ => None,
            })
            .collect()
    }
}

pub(super) fn plans() -> Vec<GroupPlan> {
    set_plans(&["cargo"])
}

pub(super) fn set_plans(sets: &[&str]) -> Vec<GroupPlan> {
    let items: Vec<Item> = sets
        .iter()
        .map(|&set| Item {
            candidate: Candidate {
                set: set.into(),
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
        })
        .collect();
    plan(&items, &[])
}

pub(super) fn scope() -> Scope {
    Scope::new(vec!["cargo".into(), "npm".into()])
}

pub(super) fn no_network(url: &str) -> Result<String, DxError> {
    Err(DxError::failure(format!("unexpected {url}")))
}

pub(super) fn rules() -> Rules<'static> {
    Rules {
        automerge: Some(Level::Patch),
        day: 0,
        export: None,
        fetch: &no_network,
        fixes_advisory: &|_| false,
        max_prs: 5,
        patches: PatchDrops::default(),
        report: &|_| {},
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
