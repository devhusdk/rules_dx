use super::{
    BAZEL_PIN, Licenses, Target, ci_name, grouped, invalid_module_code, license_failure,
    license_ids, licenses, locked_pin, plan_module, validate_init_args,
};
use crate::from_adopt;
use crate::import;
use crate::init_files;
use crate::init_files::{InitFile, agent_paths, provider};
use crate::prompt::{Prompt, is_cancel, on_a_terminal};
use alloc::collections::{BTreeMap, BTreeSet};
use clap::ValueEnum as _;
use console::Term;
use dx_adopt::user_patches::{MODULES, Module};
use dx_adopt::{AdoptError, CiProvider};
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::stdio::counted;
use dx_exec_core::common::report_dx_error;
use dx_exec_core::failure::cancel;
use dx_output::OutputMode;
use dx_plan::args::{Agent, Ci, Command, Invocation};
use dx_process::root_lock::ROOT_LOCK;
use dx_process_core::interrupted;
use std::io;
use std::io::Write;
use std::path::Path;

const CTRL_C: i32 = 2;

use crate::release_override::Releases;

const MODULE: &str = "MODULE.bazel";

enum Stop {
    Exit(i32),
    Input(io::Error),
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::Input(error)
    }
}

struct Planned {
    files: Vec<InitFile>,
    target: Target,
}

struct Questions<'ask, 'screen> {
    err: &'ask mut dyn Write,
    out: &'ask mut dyn Write,
    patches: &'ask [Module],
    platform: Option<&'ask str>,
    prompt: Prompt<'screen>,
    workspace: &'ask Path,
}

const fn asks(invocation: &Invocation, ci: bool, terminal: bool) -> bool {
    matches!(invocation.command, Command::Init)
        && !invocation.apply
        && !invocation.quiet
        && matches!(invocation.output, OutputMode::Text { quiet: false })
        && !ci
        && terminal
}

#[inline]
pub fn ask_init(
    invocation: Invocation,
    workspace: &Path,
    ci: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Invocation, i32> {
    if !asks(&invocation, ci, on_a_terminal()) {
        return Ok(invocation);
    }
    let mut term = Term::stderr();
    let questions = Questions {
        err,
        out,
        patches: MODULES,
        platform: dx_adopt::host_platform(),
        prompt: Prompt::new(&mut term, dx_output::color_enabled()),
        workspace,
    };
    questions.answered(&invocation)
}

fn check_of(chosen: &Invocation) -> Invocation {
    let mut check = chosen.clone();
    check.apply = false;
    check.accept_license.clear();
    check
}

fn listed(label: &str, prefix: &str, paths: &BTreeSet<String>) -> String {
    if paths.is_empty() {
        return String::new();
    }
    let place = if prefix.is_empty() {
        String::new()
    } else {
        format!(" in {prefix}")
    };
    let count = counted(paths.len(), "file", "files");
    let all: Vec<&String> = paths.iter().collect();
    format!("\n{label} {count}{place}:\n{}", grouped("", &all))
}

impl Questions<'_, '_> {
    fn answered(mut self, invocation: &Invocation) -> Result<Invocation, i32> {
        match self.ask(invocation) {
            Ok(chosen) => Ok(chosen),
            Err(Stop::Exit(code)) => Err(code),
            Err(Stop::Input(error)) if is_cancel(&error) => {
                let signo = interrupted().unwrap_or(CTRL_C);
                Err(cancel(invocation.output, self.out, self.err, signo))
            }
            Err(Stop::Input(error)) => {
                let problem = DxError::from_io(format!("dx init: the terminal: {error}"), &error);
                let Stop::Exit(code) = self.failed(invocation, &problem) else {
                    return Err(dx_process::operational_code());
                };
                Err(code)
            }
        }
    }

    fn failed(&mut self, invocation: &Invocation, error: &DxError) -> Stop {
        Stop::Exit(report_dx_error(
            invocation.output,
            self.out,
            self.err,
            ErrorCode::InitFailed,
            error,
        ))
    }

    fn ask(&mut self, invocation: &Invocation) -> Result<Invocation, Stop> {
        let mut chosen = invocation.clone();
        chosen.apply = true;
        if let Some(code) = validate_init_args(&chosen, self.out, self.err) {
            return Err(Stop::Exit(code));
        }
        if chosen.targets.is_empty()
            && !self.workspace.join(MODULE).exists()
            && let Some(blocker) = dx_adopt::fresh_blocker(self.workspace)
        {
            self.directory(&mut chosen, &blocker)?;
        }
        let Planned { files, target } = self.planned(&chosen)?;
        let drift = init_files::drift(&target.root, "", &files);
        let open = self.open_licenses(&chosen, &target)?;
        if drift.settled() && open.new.is_empty() {
            return Ok(check_of(&chosen));
        }
        self.preflight(&chosen, &target, &files)?;
        self.agents(&mut chosen, &target.root)?;
        self.ci(&mut chosen, &target.root)?;
        self.licenses(&mut chosen, &target, open)?;
        if !chosen.no_generate {
            chosen.no_generate = !self
                .prompt
                .confirm("Run `dx generate --apply` after init?", Some(true))?;
        }
        let summary = self.summary(&chosen)?;
        self.prompt.show(&summary)?;
        if self.prompt.confirm("Write these files?", None)? {
            return Ok(chosen);
        }
        self.prompt.show("dx init wrote nothing.\n")?;
        Err(Stop::Exit(dx_process::operational_code()))
    }

    fn planned(&mut self, chosen: &Invocation) -> Result<Planned, Stop> {
        let mut refused = |prefix: &str, error: &AdoptError| {
            let failure = from_adopt(prefix, error);
            Stop::Exit(invalid_module_code(chosen, self.out, self.err, &failure))
        };
        let target =
            Target::resolve(chosen, self.workspace).map_err(|error| refused("", &error))?;
        let files = target
            .plan()
            .map_err(|error| refused(&target.prefix, &error))?;
        Ok(Planned { files, target })
    }

    fn preflight(
        &mut self,
        chosen: &Invocation,
        target: &Target,
        files: &[InitFile],
    ) -> Result<(), Stop> {
        init_files::preflight(&target.root, &target.prefix, files)
            .and_then(|()| init_files::check_module_version(&target.root, &target.prefix))
            .map_err(|error| self.failed(chosen, &error))
    }

    fn directory(&mut self, chosen: &mut Invocation, blocker: &str) -> io::Result<()> {
        self.prompt.show(&format!(
            "This directory already has files, such as {blocker}\n"
        ))?;
        let workspace = self.workspace;
        let resolved = |dir: &str| {
            let mut at = chosen.clone();
            at.targets = vec![dir.to_owned()];
            Target::resolve(&at, workspace)
        };
        let answer = self
            .prompt
            .line("Which directory should dx set up?", ".", &|dir| {
                resolved(dir).map(drop).map_err(|error| error.to_string())
            })?;
        if resolved(&answer).is_ok_and(|target| !target.dir.is_empty()) {
            chosen.targets = vec![answer];
        }
        Ok(())
    }

    fn agents(&mut self, chosen: &mut Invocation, root: &Path) -> io::Result<()> {
        if !chosen.agents.is_empty() {
            return Ok(());
        }
        let names = Agent::ALL.map(Agent::name);
        let found = Agent::ALL
            .iter()
            .map(|agent| {
                agent_paths(*agent)
                    .iter()
                    .any(|path| root.join(path).exists())
            })
            .collect();
        let marks = self
            .prompt
            .choose_many("Which agent tools do you use?", &names, found)?;
        chosen.agents = Agent::ALL
            .into_iter()
            .zip(marks)
            .filter_map(|(agent, marked)| marked.then_some(agent))
            .collect();
        Ok(())
    }

    fn ci(&mut self, chosen: &mut Invocation, root: &Path) -> io::Result<()> {
        if chosen.ci.is_some() {
            return Ok(());
        }
        let options = Ci::value_variants();
        let names: Vec<&str> = options.iter().map(|ci| ci_name(*ci)).collect();
        let detected = CiProvider::detect(root);
        let preselected = options
            .iter()
            .position(|ci| provider(*ci) == detected)
            .unwrap_or_default();
        let index = self
            .prompt
            .choose_one("Which CI provider do you use?", &names, preselected)?;
        chosen.ci = options.get(index).copied();
        Ok(())
    }

    fn open_licenses(&mut self, chosen: &Invocation, target: &Target) -> Result<Licenses, Stop> {
        licenses(&chosen.accept_license, &target.root, self.platform).map_err(|error| {
            Stop::Exit(license_failure(chosen, target, self.out, self.err, &error))
        })
    }

    fn licenses(
        &mut self,
        chosen: &mut Invocation,
        target: &Target,
        open: Licenses,
    ) -> Result<(), Stop> {
        let mut languages: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for needed in open.missing {
            let needing = if needed.tools {
                "rules_dx's check tools, built with MSVC".to_owned()
            } else {
                needed.language
            };
            languages.entry(needed.id).or_default().push(needing);
        }
        for (id, needing) in languages {
            let terms = dx_adopt::licenses::terms_url(&id).unwrap_or_default();
            self.prompt.show(&format!(
                "Needed for {}: license {id}\n  {terms}\n",
                needing.join(", ")
            ))?;
            if !self
                .prompt
                .confirm("Do you accept its terms?", Some(false))?
            {
                break;
            }
            chosen.accept_license.push(id);
        }
        match license_ids(&chosen.accept_license, &target.root, self.platform) {
            Ok(_) => Ok(()),
            Err(error) => Err(Stop::Exit(license_failure(
                chosen, target, self.out, self.err, &error,
            ))),
        }
    }

    fn summary(&mut self, chosen: &Invocation) -> Result<String, Stop> {
        let Planned { files, target } = self.planned(chosen)?;
        self.preflight(chosen, &target, &files)?;
        let new = self.open_licenses(chosen, &target)?.new;
        let (root, prefix) = (target.root.as_path(), target.prefix.as_str());
        let mut writes = plan_module(
            root,
            prefix,
            &files,
            &new,
            Some(self.patches),
            Releases::listing(),
        )
        .map_err(|error| from_adopt(prefix, &error))
        .and_then(|module| init_files::writes(root, prefix, &files, &module))
        .map_err(|error| self.failed(chosen, &error))?;
        let pin = locked_pin(root).map_err(|error| {
            let failure = from_adopt(prefix, &error);
            self.failed(chosen, &failure)
        })?;
        if pin.is_some() && writes.changed.contains(BAZEL_PIN) {
            let _listed = writes.changed.insert(ROOT_LOCK.to_owned());
        }
        let rest = if chosen.no_generate {
            String::new()
        } else {
            let mut rest = String::new();
            for line in import::planned(root, prefix, &import::Adapters::shipped())
                .map_err(|error| self.failed(chosen, &error))?
            {
                rest.push('\n');
                rest.push_str(&line);
                rest.push('\n');
            }
            rest.push_str(
                "\nThen `dx generate --apply` writes its own files and may change these again.\n",
            );
            rest
        };
        Ok(format!(
            "{}{}{}{rest}\n{}\n",
            listed("Create", prefix, &writes.created),
            listed("Change", prefix, &writes.changed),
            listed("Delete", prefix, &writes.removed),
            target.same_command(chosen, cfg!(windows))
        ))
    }
}

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;
