use crate::env_key;
use crate::host::{Call, Host};
use crate::jacoco;
use crate::oci;
use crate::schema::{
    Capture, CleanReport, Command, Convergence, EXECROOT, FILE_DIRS, FILES, FILES_JOINED, Fix,
    Globs, IF_CHANGED, Plan, Rendered, Results, Run, SCRATCH, SCRATCH_URL, Stage, Step,
    literal_glob,
};
use crate::scratch::{Scratch, ShortTmp};
use crate::semanticdb;
use crate::spawn::{self, Output};
use crate::{
    Os, Root, crash_line, expanded, file_url, launcher, quoted_parent_dirs, scrubbed, sorted_json,
    tokenized, wrapper,
};
use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use core::time::Duration;
use core::{mem, slice};
use quality_manifest::arm_template::resource_list;
use quality_manifest::rendered::{document_batches, split_rendered};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const TEMP_VARS: [&str; 3] = ["TMPDIR", "TEMP", "TMP"];

pub(crate) const TIMEOUT: Duration = spawn::TIMEOUT;
const NAMED_FILES: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExecError(pub String);

impl fmt::Display for ExecError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

type Texts = BTreeMap<String, String>;

struct Engine<'plan> {
    context: BTreeMap<String, Vec<u8>>,
    exec_root: PathBuf,
    host: Option<&'plan dyn Host>,
    initial: &'plan Texts,
    os: Os,
    plan: &'plan Plan,
    scratch_parent: PathBuf,
    timeout: Duration,
    tool_files: Vec<Vec<(String, PathBuf)>>,
}

#[derive(Clone, Copy)]
struct Origin<'batch> {
    batch: &'batch [String],
    changed: bool,
    recheck: bool,
    stage: usize,
}

struct Session {
    live: Vec<String>,
    scratch: Scratch,
}

struct Spawned {
    args: Vec<String>,
    out: Output,
    real_dirs: Vec<String>,
    tmp_dir: Option<String>,
}

impl Engine<'_> {
    fn batches(
        &self,
        commands: &[&Command],
        budget: u64,
        root: &str,
        files: &[String],
    ) -> Result<Vec<Vec<usize>>, ExecError> {
        let limit = usize::try_from(budget).unwrap_or(usize::MAX);
        let (mut head_bytes, mut head_units) = (0, 0);
        for command in commands {
            let (bytes, units) = argv_units(&self.expand(command, root, &[], true)?);
            head_bytes = head_bytes.max(bytes);
            head_units = head_units.max(units);
        }
        let lists_dirs = commands
            .iter()
            .any(|command| command.argv.iter().any(|item| item.contains(FILE_DIRS)));
        let mut batches: Vec<Vec<usize>> = Vec::new();
        let mut current: Vec<usize> = Vec::new();
        let mut bytes = head_bytes;
        let mut units = head_units;
        let globs = commands
            .iter()
            .any(|command| command.globs != Globs::Literal);
        for (index, file) in files.iter().enumerate() {
            let (one_bytes, one_units) = if globs {
                file_units(&literal_glob(file), lists_dirs)
            } else {
                file_units(file, lists_dirs)
            };
            let fits = current.is_empty()
                || (bytes.saturating_add(one_bytes) <= limit
                    && units.saturating_add(one_units) <= limit);
            if !fits {
                batches.push(mem::take(&mut current));
                bytes = head_bytes;
                units = head_units;
            }
            current.push(index);
            bytes = bytes.saturating_add(one_bytes);
            units = units.saturating_add(one_units);
        }
        if !current.is_empty() || batches.is_empty() {
            batches.push(current);
        }
        Ok(batches)
    }

    fn captured(
        stage: &Stage,
        step: &Step,
        out: &Output,
        root: &str,
        exec_root: &str,
        roots: &[Root<'_>],
    ) -> Result<BTreeMap<String, Vec<u8>>, ExecError> {
        let tool = &stage.tool;
        let mut files = BTreeMap::new();
        for template in &step.command.outputs {
            let path = expanded(template, root, exec_root);
            let name = String::from_utf8_lossy(&tokenized(path.as_bytes(), roots)).into_owned();
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(err) if err.kind() != io::ErrorKind::NotFound => {
                    return Err(failed(tool, format!("read output {path}: {err}")));
                }
                Err(_) if step.results.is_explained(out) => continue,
                Err(_) => {
                    let reason = format!("check did not write {name}");
                    return Err(crashed(stage, &reason, &printed(out)));
                }
            };
            fs::remove_file(&path)
                .map_err(|err| failed(tool, format!("remove output {path}: {err}")))?;
            let _unused = files.insert(name, bytes);
        }
        Ok(files)
    }

    fn changed(&self, paths: &[String], texts: &Texts) -> Vec<bool> {
        paths
            .iter()
            .map(|path| texts.get(path) != self.initial.get(path))
            .collect()
    }

    fn check(
        &self,
        index: usize,
        stage: &Stage,
        texts: &Texts,
        recheck: bool,
        runs: &mut Vec<Run>,
    ) -> Result<(), ExecError> {
        let Some(first) = stage.checks.first() else {
            return Ok(());
        };
        let tool = stage.tool.as_str();
        let mut subset: BTreeMap<&str, &str> = BTreeMap::new();
        for path in &stage.files {
            let text = texts
                .get(path)
                .ok_or_else(|| ExecError(format!("missing file {path:?}")))?;
            let _unused = subset.insert(path, text);
        }
        let scratch = self.scratch(tool)?;
        Self::stage_placeholders(&scratch, stage)?;
        self.stage_tool_files(index, &scratch, tool)?;
        let mut files = Vec::with_capacity(subset.len());
        let mut rels = Vec::with_capacity(subset.len());
        for (path, text) in subset {
            files.push(Self::write(&scratch, tool, path, text.as_bytes())?);
            rels.push(path.to_owned());
        }
        self.stage_context(&scratch, tool)?;
        let root = utf8_root(&scratch)?.to_owned();
        let layout = self.layout(
            &[&first.command],
            stage.check_budget,
            &root,
            &files,
            &self.changed(&rels, texts),
        )?;
        for (changed, batch) in layout {
            let mut batch_files = Vec::with_capacity(batch.len());
            let mut batch_rels = Vec::with_capacity(batch.len());
            for at in batch {
                let (Some(file), Some(rel)) = (files.get(at), rels.get(at)) else {
                    return Err(failed(tool, "check batch out of range"));
                };
                batch_files.push(file.clone());
                batch_rels.push(rel.clone());
            }
            let origin = Origin {
                batch: &batch_rels,
                changed,
                recheck,
                stage: index,
            };
            let failing = self.steps(stage, &scratch, origin, &batch_files, false, runs)?;
            if stage.per_file_on_failure && batch_files.len() >= 2 && failing {
                for (file, rel) in batch_files.iter().zip(&batch_rels) {
                    let single = Origin {
                        batch: slice::from_ref(rel),
                        ..origin
                    };
                    let _failing =
                        self.steps(stage, &scratch, single, slice::from_ref(file), true, runs)?;
                }
            }
        }
        scratch
            .close()
            .map_err(|err| failed(tool, format!("scratch cleanup: {err}")))
    }

    fn check_all(
        &self,
        texts: &Texts,
        recheck: bool,
        runs: &mut Vec<Run>,
    ) -> Result<Vec<BTreeSet<String>>, ExecError> {
        let mut clean = Vec::with_capacity(self.plan.stages.len());
        for (index, stage) in self.plan.stages.iter().enumerate() {
            let before = runs.len();
            self.check(index, stage, texts, recheck, runs)?;
            let report = stage
                .fix
                .as_ref()
                .map_or(CleanReport::None, |fix| fix.clean_report);
            let mut proven: BTreeSet<&str> = BTreeSet::new();
            let mut doubted: BTreeSet<&str> = BTreeSet::new();
            for run in runs.iter().skip(before) {
                let found = report.clean_files(run, texts);
                doubted.extend(
                    run.batch
                        .iter()
                        .map(String::as_str)
                        .filter(|path| !found.contains(path)),
                );
                proven.extend(found);
            }
            clean.push(
                proven
                    .difference(&doubted)
                    .map(|&path| path.to_owned())
                    .collect(),
            );
        }
        Ok(clean)
    }

    fn converge(
        &self,
        initial: &Texts,
        clean: &[BTreeSet<String>],
    ) -> Result<(Texts, u32, Convergence), ExecError> {
        let mut sessions = BTreeMap::new();
        let outcome = self.rounds(&mut sessions, initial, clean);
        let mut closed = Ok(());
        for (index, session) in sessions {
            let tool = self
                .plan
                .stages
                .get(index)
                .map_or("", |stage| stage.tool.as_str());
            let result = session
                .scratch
                .close()
                .map_err(|err| failed(tool, format!("scratch cleanup: {err}")));
            if closed.is_ok() {
                closed = result;
            }
        }
        let converged = outcome?;
        closed?;
        Ok(converged)
    }

    fn expand(
        &self,
        command: &Command,
        root: &str,
        files: &[String],
        changed: bool,
    ) -> Result<Vec<String>, ExecError> {
        let exec_root = path_text(&self.exec_root)?;
        let mut argv = Vec::with_capacity(command.argv.len().saturating_add(files.len()));
        for item in &command.argv {
            if let Some(arg) = item.strip_prefix(IF_CHANGED) {
                if changed {
                    argv.push(expanded(arg, root, &exec_root));
                }
            } else if item == FILES {
                let cwd = Path::new(root).join(&command.cwd);
                argv.extend(files.iter().map(|file| file_arg(command.globs, file, &cwd)));
            } else if let Some(joined) = join_files(item, files) {
                argv.push(expanded(&joined, root, &exec_root));
            } else if item.contains(FILE_DIRS) {
                let dirs = quoted_parent_dirs(files.iter().map(Path::new)).unwrap_or_default();
                argv.push(expanded(&item.replace(FILE_DIRS, &dirs), root, &exec_root));
            } else {
                argv.push(expanded(item, root, &exec_root));
            }
        }
        if let Some(first) = argv.first_mut()
            && Path::new(first.as_str()).is_relative()
        {
            *first = path_text(&self.exec_root.join(first.as_str()))?;
        }
        Ok(argv)
    }

    fn fix(
        &self,
        sessions: &mut BTreeMap<usize, Session>,
        index: usize,
        stage: &Stage,
        current: &Texts,
        targets: &[String],
    ) -> Result<Texts, ExecError> {
        let tool = stage.tool.as_str();
        let text_of = |path: &String| {
            current
                .get(path)
                .ok_or_else(|| ExecError(format!("missing file {path:?}")))
        };
        let Some(fix) = stage.fix.as_ref().filter(|_| !targets.is_empty()) else {
            return targets
                .iter()
                .map(|path| Ok((path.clone(), text_of(path)?.clone())))
                .collect();
        };
        let session = match sessions.entry(index) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(slot) => slot.insert(self.open(index, stage)?),
        };
        let mut absolute = Vec::with_capacity(targets.len());
        for path in targets {
            absolute.push(path_text(
                &session
                    .scratch
                    .resolve(Path::new(path))
                    .map_err(|err| failed(tool, format!("scratch file: {err}")))?,
            )?);
        }
        let root = utf8_root(&session.scratch)?.to_owned();
        let mut fixed = Texts::new();
        let mut spawns: Vec<&Command> = vec![&fix.command];
        spawns.extend(fix.groups.iter().map(|group| &group.command));
        let layout = self.layout(
            &spawns,
            Some(fix.batch_budget),
            &root,
            &absolute,
            &self.changed(targets, current),
        )?;
        for (changed, batch) in layout {
            let mut batch_targets = Vec::with_capacity(batch.len());
            let mut batch_files = Vec::with_capacity(batch.len());
            for at in &batch {
                let (Some(path), Some(file)) = (targets.get(*at), absolute.get(*at)) else {
                    return Err(failed(tool, "fix batch out of range"));
                };
                batch_targets.push(path.clone());
                batch_files.push(file.clone());
            }
            self.stage(session, (index, stage), current, &batch_targets)?;
            let accepted =
                self.spawn_fix((stage, fix), session, &batch_targets, &batch_files, changed)?;
            if accepted || batch_files.len() == 1 {
                for (path, file) in batch_targets.iter().zip(&batch_files) {
                    let text = if accepted {
                        Self::fixed_text(tool, fix, path, text_of(path)?, file)?
                    } else {
                        text_of(path)?.clone()
                    };
                    let _unused = fixed.insert(path.clone(), text);
                }
                continue;
            }
            for (path, file) in batch_targets.iter().zip(&batch_files) {
                self.stage(session, (index, stage), current, slice::from_ref(path))?;
                let text = if self.spawn_fix(
                    (stage, fix),
                    session,
                    slice::from_ref(path),
                    slice::from_ref(file),
                    changed,
                )? {
                    Self::fixed_text(tool, fix, path, text_of(path)?, file)?
                } else {
                    text_of(path)?.clone()
                };
                let _unused = fixed.insert(path.clone(), text);
            }
        }
        Ok(fixed)
    }

    fn fixed_text(
        tool: &str,
        fix: &Fix,
        path: &str,
        before: &str,
        absolute: &str,
    ) -> Result<String, ExecError> {
        let bytes =
            fs::read(absolute).map_err(|err| failed(tool, format!("re-read fixed file: {err}")))?;
        let mut text = String::from_utf8(bytes)
            .map_err(|err| failed(tool, format!("fixed file is not UTF-8: {err}")))?;
        if fix.match_newlines && !before.contains('\r') {
            text = text.replace("\r\n", "\n");
        }
        if fix.cell_sources
            && Path::new(path)
                .extension()
                .is_some_and(|ext| ext == "ipynb")
        {
            return quality_notebook::splice_sources(before, &text)
                .map_err(|err| failed(tool, format!("{path}: {err}")));
        }
        if fix.outputs_only {
            let want = quality_notebook::strip_outputs(before)
                .map_err(|err| failed(tool, format!("{path}: {err}")))?;
            if text != want {
                return Err(failed(
                    tool,
                    format!("{path}: rewrite changed more than outputs and execution counts"),
                ));
            }
        }
        Ok(text)
    }

    fn layout(
        &self,
        commands: &[&Command],
        budget: Option<u64>,
        root: &str,
        files: &[String],
        changed: &[bool],
    ) -> Result<Vec<(bool, Vec<usize>)>, ExecError> {
        let split = commands
            .iter()
            .flat_map(|command| &command.argv)
            .any(|item| item.starts_with(IF_CHANGED));
        let states: &[bool] = if split { &[false, true] } else { &[false] };
        let mut layout = Vec::new();
        for &state in states {
            let (indices, taken): (Vec<usize>, Vec<String>) = files
                .iter()
                .zip(changed)
                .enumerate()
                .filter(|(_, pair)| !split || *pair.1 == state)
                .map(|(index, pair)| (index, pair.0.clone()))
                .unzip();
            if split && taken.is_empty() {
                continue;
            }
            let batches = match budget {
                Some(budget) => self.batches(commands, budget, root, &taken)?,
                None => vec![(0..taken.len()).collect()],
            };
            layout.extend(batches.into_iter().map(|batch| {
                let picked = batch.iter().filter_map(|&at| indices.get(at).copied());
                (state, picked.collect())
            }));
        }
        Ok(layout)
    }

    fn open(&self, index: usize, stage: &Stage) -> Result<Session, ExecError> {
        let tool = stage.tool.as_str();
        let scratch = self.scratch(tool)?;
        self.stage_context(&scratch, tool)?;
        Self::stage_placeholders(&scratch, stage)?;
        self.stage_tool_files(index, &scratch, tool)?;
        Ok(Session {
            live: Vec::new(),
            scratch,
        })
    }

    fn prepare(
        tool: &str,
        command: &Command,
        root: &str,
        exec_root: &str,
    ) -> Result<(), ExecError> {
        for dir in &command.make_dirs {
            let path = expanded(dir, root, exec_root);
            fs::create_dir_all(&path)
                .map_err(|err| failed(tool, format!("create dir {path}: {err}")))?;
        }
        for (path, text) in &command.make_files {
            write_made(
                tool,
                &expanded(path, root, exec_root),
                expanded(text, root, exec_root).as_bytes(),
            )?;
        }
        for copy in &command.make_copies {
            dx_tool_sys::tree::copy(
                Path::new(&expanded(&copy.0, root, exec_root)),
                Path::new(&expanded(&copy.1, root, exec_root)),
            )
            .map_err(|err| failed(tool, err.to_string()))?;
        }
        for archive in &command.make_archives {
            let layout = expanded(&archive.0, root, exec_root);
            let target = expanded(&archive.1, root, exec_root);
            if let Some(parent) = Path::new(&target).parent() {
                fs::create_dir_all(parent).map_err(|err| {
                    failed(tool, format!("create dir {}: {err}", parent.display()))
                })?;
            }
            oci::docker_archive(Path::new(&layout), Path::new(&target))
                .map_err(|err| failed(tool, format!("archive {layout}: {err}")))?;
        }
        for extract in &command.make_extracts {
            let jar = expanded(&extract.0, root, exec_root);
            let into = expanded(&extract.1, root, exec_root);
            extract_semanticdb(Path::new(&jar), Path::new(&into))
                .map_err(|err| failed(tool, format!("extract {jar}: {err}")))?;
        }
        Ok(())
    }

    fn record(
        stage: &Stage,
        step: &Step,
        spawned: Spawned,
        root: &str,
        exec_root: &str,
        optional: bool,
        (origin, at): (Origin<'_>, usize),
    ) -> Result<Run, ExecError> {
        let roots = spawned.roots(root, exec_root);
        let files = Self::captured(stage, step, &spawned.out, root, exec_root, &roots)?;
        let fixed = |bytes: &[u8]| scrubbed(&tokenized(bytes, &roots), &step.command.scrub);
        let ordered = |bytes: &[u8]| {
            let bytes = fixed(bytes);
            if step.command.sort_json {
                sorted_json(&bytes)
            } else {
                bytes
            }
        };
        Ok(Run {
            batch: origin.batch.to_vec(),
            code: spawned.out.exit.as_ref().ok().copied(),
            files: files
                .into_iter()
                .map(|(path, bytes)| (path, ordered(&bytes)))
                .collect(),
            optional,
            recheck: origin.recheck,
            stage: u64::try_from(origin.stage).unwrap_or(u64::MAX),
            stderr: fixed(&spawned.out.stderr),
            step: u64::try_from(at).unwrap_or(u64::MAX),
            stdout: ordered(&spawned.out.stdout),
            args: spawned.args,
        })
    }

    fn rendered(
        &self,
        stage: &Stage,
        (step_at, step): (usize, &Step),
        rendered: &Rendered,
        scratch: &Scratch,
        (origin, optional): (Origin<'_>, bool),
        runs: &mut Vec<Run>,
    ) -> Result<bool, ExecError> {
        let tool = stage.tool.as_str();
        let root = utf8_root(scratch)?;
        let exec_root = path_text(&self.exec_root)?;
        let Ok(bytes) = fs::read(expanded(&rendered.from, root, &exec_root)) else {
            return Ok(true);
        };
        let Ok(files) = split_rendered(&bytes) else {
            return Ok(true);
        };
        let owns = |path: &str| stage.files.iter().any(|file| file == path);
        let docs = expanded(&rendered.docs, root, &exec_root);
        let mut passed = true;
        for batch in document_batches(&files, &rendered.chart_root, &owns) {
            let mut paths = Vec::with_capacity(batch.len());
            for (at, text) in batch.iter().enumerate() {
                let path = path_text(&Path::new(&docs).join(format!("{at}.yaml")))?;
                write_made(tool, &path, text.as_bytes())?;
                paths.push(path);
            }
            let spawned = self.spawn(tool, &step.command, scratch, &paths, origin.changed)?;
            passed &= finished(stage, "check", &step.results, &spawned.out, &paths)? == 0i32;
            runs.push(Self::record(
                stage,
                step,
                spawned,
                root,
                &exec_root,
                optional,
                (origin, step_at),
            )?);
        }
        Ok(passed)
    }

    fn rounds(
        &self,
        sessions: &mut BTreeMap<usize, Session>,
        initial: &Texts,
        clean: &[BTreeSet<String>],
    ) -> Result<(Texts, u32, Convergence), ExecError> {
        let mut current = initial.clone();
        let mut seen: Vec<Texts> = Vec::new();
        let mut completed = 0;
        let mut dirty: BTreeSet<String> = BTreeSet::new();
        for round in 1..=self.plan.max_rounds {
            completed = round;
            let mut touched: BTreeSet<String> = BTreeSet::new();
            for (index, stage) in self.plan.stages.iter().enumerate() {
                let known_clean = clean.get(index);
                let mut picked: BTreeSet<&str> = BTreeSet::new();
                let targets: Vec<String> = stage
                    .files
                    .iter()
                    .filter(|path| {
                        if round == 1 {
                            !known_clean.is_some_and(|files| files.contains(*path))
                                || current.get(*path) != initial.get(*path)
                        } else {
                            dirty.contains(*path) || touched.contains(*path)
                        }
                    })
                    .filter(|path| picked.insert(path.as_str()))
                    .cloned()
                    .collect();
                if targets.is_empty() {
                    continue;
                }
                for path in &targets {
                    if !current.contains_key(path) {
                        return Err(ExecError(format!("missing file {path:?}")));
                    }
                }
                let mut fixed = self.fix(sessions, index, stage, &current, &targets)?;
                for path in &targets {
                    let next = fixed
                        .remove(path)
                        .ok_or_else(|| ExecError(format!("missing file {path:?}")))?;
                    if current.get(path) != Some(&next) {
                        let _unused = touched.insert(path.clone());
                    }
                    let _unused = current.insert(path.clone(), next);
                }
            }
            if touched.is_empty() {
                return Ok((current, completed, Convergence::Stable));
            }
            if current == *initial || seen.contains(&current) {
                return Ok((current, completed, Convergence::Oscillation));
            }
            seen.push(current.clone());
            dirty = touched;
        }
        Ok((current, completed, Convergence::IterationLimit))
    }

    fn scratch(&self, tool: &str) -> Result<Scratch, ExecError> {
        Scratch::create(&self.scratch_parent).map_err(|err| failed(tool, format!("scratch: {err}")))
    }

    fn spawn(
        &self,
        tool: &str,
        command: &Command,
        scratch: &Scratch,
        files: &[String],
        changed: bool,
    ) -> Result<Spawned, ExecError> {
        let root = utf8_root(scratch)?;
        let argv = self.expand(command, root, files, changed)?;
        if let Some(max) = enforced_argv_limit(self.os, command.argv_limit) {
            let units = argv_units(&argv)
                .1
                .saturating_add(argv.len().saturating_mul(2));
            if u64::try_from(units).map_or(true, |count| count > max) {
                return Err(failed(
                    tool,
                    format!(
                        "selection too large for one {tool} spawn: {units} of {max} command-line characters"
                    ),
                ));
            }
        }
        let exec_root = path_text(&self.exec_root)?;
        Self::prepare(tool, command, root, &exec_root)?;
        let _held = held(tool, &expanded(&command.lock, root, &exec_root))?;
        let mut env: Vec<(OsString, OsString)> = command
            .env
            .iter()
            .map(|pair| {
                (
                    OsString::from(&pair.0),
                    OsString::from(expanded(&pair.1, root, &exec_root)),
                )
            })
            .collect();
        if inherits_host_env(self.os) {
            for key in &command.inherit {
                if let (false, Some(value)) = (env_key::has(&env, key), env::var_os(key)) {
                    env.push((OsString::from(key), value));
                }
            }
        }
        if !command.path_tools.is_empty() {
            let dir = self.write_path_tools(tool, command, scratch)?;
            env_key::set(&mut env, "PATH", dir.into_os_string());
        }
        if !command.dll_dirs.is_empty() {
            let dirs = command
                .dll_dirs
                .iter()
                .map(|dir| PathBuf::from(expanded(dir, root, &exec_root)));
            env_key::prepend_paths(&mut env, "PATH", dirs)
                .map_err(|err| failed(tool, format!("dll search path: {err}")))?;
        }
        let declared = ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE"]
            .iter()
            .any(|name| env_key::has(&env, name));
        if !declared && let Some(program) = argv.first() {
            env.extend(launcher::runfiles_env(command.runfiles, Path::new(program)));
        }
        let short_tmp = if uses_short_tmp(self.os, command.short_tmp) {
            let dir = ShortTmp::create().map_err(|err| failed(tool, format!("temp dir: {err}")))?;
            for pair in &mut env {
                if TEMP_VARS.contains(&pair.0.to_string_lossy().as_ref()) {
                    dir.path().as_os_str().clone_into(&mut pair.1);
                }
            }
            Some(dir)
        } else {
            None
        };
        let cwd = scratch.root().join(&command.cwd);
        let mut os_argv: Vec<OsString> = argv.iter().map(OsString::from).collect();
        if command.resolve_program
            && let Some(first) = os_argv.first_mut()
            && let Ok(real) = fs::canonicalize(&*first)
        {
            *first = without_verbatim(real).into_os_string();
        }
        for template in &command.resolve_args {
            let named = expanded(template, root, &exec_root);
            for arg in os_argv.iter_mut().skip(1) {
                if *arg == OsString::from(&named)
                    && let Ok(real) = fs::canonicalize(&*arg)
                {
                    *arg = without_verbatim(real).into_os_string();
                }
            }
        }
        if tool == "bicep" {
            fn walk(dir: &std::path::Path, out: &mut String) {
                for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                    let path = entry.path();
                    out.push_str(&format!(
                        "  {} {:?}\n",
                        path.display(),
                        fs::metadata(&path).map(|m| (m.is_dir(), m.len()))
                    ));
                    if path.ends_with("bicepconfig.json") {
                        out.push_str(&fs::read_to_string(&path).unwrap_or_default());
                    }
                    if path.is_dir() {
                        walk(&path, out);
                    }
                }
            }
            let mut dump = format!("argv={os_argv:?}\ncwd={cwd:?}\nenv={env:?}\n");
            walk(scratch.root(), &mut dump);
            dump.push_str(
                &fs::read_to_string(scratch.root().join("bicepconfig.json"))
                    .unwrap_or_else(|err| err.to_string()),
            );
            return Err(failed(tool, dump));
        }
        let hosted = self
            .host
            .map(|host| {
                host.call(&Call {
                    argv: &os_argv,
                    cwd: &cwd,
                    env: &env,
                    limit: time_limit(tool, self.timeout),
                    serve: command.serve,
                })
            })
            .transpose()
            .map_err(|err| failed(tool, format!("host: {err}{}", on_files(root, files))))?
            .flatten();
        let out = match hosted {
            Some(out) => out,
            None => {
                spawn::run(&os_argv, &cwd, &env, time_limit(tool, self.timeout)).map_err(|err| {
                    let program = argv.first().map_or("", String::as_str);
                    failed(
                        tool,
                        format!("spawn: {program}{}: {err}", on_files(root, files)),
                    )
                })?
            }
        };
        let tmp_dir = short_tmp.map(|dir| path_text(dir.path())).transpose()?;
        let real_dirs = real_roots(&self.exec_root, command, &argv, root, &exec_root);
        let recorded = argv
            .iter()
            .skip(1)
            .map(|arg| {
                arg.replace(&file_url(root), SCRATCH_URL)
                    .replace(root, SCRATCH)
                    .replace(&exec_root, EXECROOT)
            })
            .collect();
        Ok(Spawned {
            args: recorded,
            out,
            real_dirs,
            tmp_dir,
        })
    }

    fn spawn_fix(
        &self,
        (stage, fix): (&Stage, &Fix),
        session: &Session,
        names: &[String],
        files: &[String],
        changed: bool,
    ) -> Result<bool, ExecError> {
        if fix.groups.is_empty() {
            return self.spawn_fix_command((stage, fix), &fix.command, session, files, changed);
        }
        let mut accepted = true;
        for group in &fix.groups {
            let taken: Vec<String> = names
                .iter()
                .zip(files)
                .filter(|pair| group.files.contains(pair.0))
                .map(|pair| pair.1.clone())
                .collect();
            if !taken.is_empty() {
                accepted &=
                    self.spawn_fix_command((stage, fix), &group.command, session, &taken, changed)?;
            }
        }
        Ok(accepted)
    }

    fn spawn_fix_command(
        &self,
        (stage, fix): (&Stage, &Fix),
        command: &Command,
        session: &Session,
        files: &[String],
        changed: bool,
    ) -> Result<bool, ExecError> {
        let out = self
            .spawn(&stage.tool, command, &session.scratch, files, changed)?
            .out;
        if let Some(line) = crash_line(&fix.crash, &out.stderr) {
            return Err(crashed(stage, "fixer crashed", &line));
        }
        let code = finished(stage, "fixer", &fix.results, &out, files)?;
        let accepted = fix.accept.contains(&code) && (!fix.quiet_stderr || out.stderr.is_empty());
        if fix.outputs_only && !accepted {
            return Err(crashed(
                stage,
                &format!("fixer exited {code}"),
                String::from_utf8_lossy(&out.stderr).trim(),
            ));
        }
        Ok(accepted)
    }

    fn stage(
        &self,
        session: &mut Session,
        (index, stage): (usize, &Stage),
        current: &Texts,
        targets: &[String],
    ) -> Result<(), ExecError> {
        let tool = stage.tool.as_str();
        for path in mem::take(&mut session.live) {
            if targets.contains(&path) {
                continue;
            }
            if stage.placeholders.contains(&path) {
                let _staged = Self::write(&session.scratch, tool, &path, b"")?;
            } else {
                session
                    .scratch
                    .remove(&path)
                    .map_err(|err| failed(tool, format!("unstage {path}: {err}")))?;
            }
        }
        let tool_files = self.tool_files.get(index).into_iter().flatten();
        let configs = tool_files
            .map(|pair| &pair.0)
            .filter(|path| stage.files.contains(path));
        for path in targets.iter().chain(configs) {
            let text = current
                .get(path)
                .ok_or_else(|| ExecError(format!("missing file {path:?}")))?;
            let _staged = Self::write(&session.scratch, tool, path, text.as_bytes())?;
        }
        targets.clone_into(&mut session.live);
        Ok(())
    }

    fn steps(
        &self,
        stage: &Stage,
        scratch: &Scratch,
        origin: Origin<'_>,
        files: &[String],
        optional: bool,
        runs: &mut Vec<Run>,
    ) -> Result<bool, ExecError> {
        let tool = stage.tool.as_str();
        let root = utf8_root(scratch)?;
        let exec_root = path_text(&self.exec_root)?;
        let mut failing = false;
        let mut passed = true;
        for (at, step) in stage.checks.iter().enumerate() {
            if step.if_ok && !passed {
                continue;
            }
            let checked = Origin {
                batch: step.files.as_deref().unwrap_or(origin.batch),
                ..origin
            };
            if let Some(rendered) = step.rendered.as_ref() {
                passed = self.rendered(
                    stage,
                    (at, step),
                    rendered,
                    scratch,
                    (checked, optional),
                    runs,
                )?;
                failing |= !passed;
                continue;
            }
            let spawned = self.spawn(tool, &step.command, scratch, files, origin.changed)?;
            passed = finished(stage, "check", &step.results, &spawned.out, files)? == 0i32;
            failing |= !passed;
            if let Some(stdout_to) = step.stdout_to.as_ref().filter(|_| passed) {
                let path = expanded(&stdout_to.path, root, &exec_root);
                if stdout_to.arm_template {
                    let listed = resource_list(&spawned.out.stdout)
                        .map_err(|err| failed(tool, format!("ARM template: {err}")))?;
                    write_made(tool, &path, &listed)?;
                } else {
                    write_made(tool, &path, &spawned.out.stdout)?;
                }
            }
            runs.push(Self::record(
                stage,
                step,
                spawned,
                root,
                &exec_root,
                optional,
                (checked, at),
            )?);
        }
        Ok(failing)
    }

    fn stage_context(&self, scratch: &Scratch, tool: &str) -> Result<(), ExecError> {
        for (path, bytes) in &self.context {
            let _staged = Self::write(scratch, tool, path, bytes)?;
        }
        Ok(())
    }

    fn stage_placeholders(scratch: &Scratch, stage: &Stage) -> Result<(), ExecError> {
        for path in &stage.placeholders {
            let _staged = Self::write(scratch, &stage.tool, path, b"")?;
        }
        Ok(())
    }

    fn stage_tool_files(
        &self,
        index: usize,
        scratch: &Scratch,
        tool: &str,
    ) -> Result<(), ExecError> {
        let unstaged = |rel: &str, err: io::Error| {
            failed(tool, format!("cannot stage tool file {rel:?}: {err}"))
        };
        let mut stores = BTreeMap::new();
        for pair in self.tool_files.get(index).into_iter().flatten() {
            let (rel, from) = (&pair.0, &pair.1);
            let staged = if is_package(rel, from) {
                stores.extend(package_store(rel, from));
                scratch.link(rel, &self.exec_root.join(from))
            } else {
                scratch.copy(rel, from).and_then(|staged| {
                    if staged.extension().is_some_and(|ext| ext == "jar") {
                        jacoco::restore_classes(from, &staged)
                    } else {
                        Ok(())
                    }
                })
            };
            staged.map_err(|err| unstaged(rel, err))?;
        }
        for (rel, from) in stores {
            let folder = self.exec_root.join(from);
            if folder.try_exists().map_err(|err| unstaged(&rel, err))? {
                scratch
                    .link(&rel, &folder)
                    .map_err(|err| unstaged(&rel, err))?;
            }
        }
        Ok(())
    }

    fn write(scratch: &Scratch, tool: &str, rel: &str, bytes: &[u8]) -> Result<String, ExecError> {
        let written = scratch
            .write(rel, bytes)
            .map_err(|err| failed(tool, format!("scratch file: {err}")))?;
        path_text(&written)
    }

    fn write_path_tools(
        &self,
        tool: &str,
        command: &Command,
        scratch: &Scratch,
    ) -> Result<PathBuf, ExecError> {
        let dir = scratch.root().join(wrapper::PATH_TOOLS_DIR);
        fs::create_dir_all(&dir).map_err(|err| failed(tool, format!("path tools dir: {err}")))?;
        for helper in &command.path_tools {
            let binary = self.exec_root.join(&helper.binary);
            let env: Vec<(String, String)> = launcher::runfiles_env(helper.runfiles, &binary)
                .iter()
                .map(|pair| {
                    (
                        pair.0.to_string_lossy().into_owned(),
                        pair.1.to_string_lossy().into_owned(),
                    )
                })
                .collect();
            wrapper::write_path_wrapper(
                &dir,
                &helper.name,
                &path_text(&binary)?,
                &helper.args,
                &env,
            )
            .map_err(|err| failed(tool, format!("path tool {}: {err}", helper.name)))?;
        }
        Ok(dir)
    }
}

impl Spawned {
    fn roots<'text>(&'text self, scratch: &'text str, exec_root: &'text str) -> Vec<Root<'text>> {
        let mut roots = vec![Root::scratch(scratch), Root::execroot(exec_root)];
        roots.extend(self.real_dirs.iter().map(|dir| Root::execroot(dir)));
        roots.extend(self.tmp_dir.as_deref().map(Root::short_tmp));
        roots
    }
}

fn write_made(tool: &str, path: &str, bytes: &[u8]) -> Result<(), ExecError> {
    let target = Path::new(path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| failed(tool, format!("create dir {}: {err}", parent.display())))?;
    }
    fs::write(target, bytes).map_err(|err| failed(tool, format!("write {path}: {err}")))
}

fn finished(
    stage: &Stage,
    role: &str,
    results: &Results,
    out: &Output,
    files: &[String],
) -> Result<i32, ExecError> {
    results
        .exit_code(role, out, files)
        .map_err(|reason| crashed(stage, &reason, &printed(out)))
}

fn crashed(stage: &Stage, reason: &str, output: &str) -> ExecError {
    let mut detail = reason.to_owned();
    if let Some(config) = &stage.config {
        detail = format!("{detail} (config {config})");
    }
    if !output.is_empty() {
        detail = format!("{detail}: {output}");
    }
    failed(&stage.tool, detail)
}

fn printed(out: &Output) -> String {
    [&out.stderr, &out.stdout]
        .into_iter()
        .map(|bytes| String::from_utf8_lossy(bytes).trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn failed(tool: &str, detail: impl fmt::Display) -> ExecError {
    ExecError(format!("{tool}: {detail}"))
}

fn on_files(root: &str, files: &[String]) -> String {
    let named: Vec<String> = files
        .iter()
        .take(NAMED_FILES)
        .map(|file| {
            let path = Path::new(file);
            path.strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string()
        })
        .collect();
    match files.len() - named.len() {
        0 if named.is_empty() => String::new(),
        0 => format!(" on {}", named.join(", ")),
        more => format!(" on {} and {more} more", named.join(", ")),
    }
}

fn real_roots(
    exec_root: &Path,
    command: &Command,
    argv: &[String],
    scratch: &str,
    exec_text: &str,
) -> Vec<String> {
    let named: Vec<String> = command
        .resolve_args
        .iter()
        .map(|template| expanded(template, scratch, exec_text))
        .collect();
    let planned = argv
        .first()
        .into_iter()
        .chain(command.path_tools.iter().map(|helper| &helper.binary))
        .chain(&named);
    let tail: PathBuf = exec_root
        .components()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let mut dirs = Vec::new();
    let mut found = |dir: &Path| {
        if dir != exec_root
            && let Some(text) = dir.to_str()
            && !dirs.iter().any(|known| known == text)
        {
            dirs.push(text.to_owned());
        }
    };
    if let Ok(canonical) = fs::canonicalize(exec_root) {
        found(&without_verbatim(canonical));
    }
    for path in planned {
        let rel = Path::new(path)
            .strip_prefix(exec_root)
            .unwrap_or_else(|_| Path::new(path));
        if rel.is_absolute() || rel.as_os_str().is_empty() {
            continue;
        }
        let Ok(resolved) = fs::canonicalize(exec_root.join(rel)) else {
            continue;
        };
        let canonical = without_verbatim(resolved);
        if canonical.ends_with(rel)
            && let Some(dir) = canonical.ancestors().nth(rel.components().count())
            && dir.ends_with(&tail)
        {
            found(dir);
        }
    }
    dirs
}

fn utf8_root(scratch: &Scratch) -> Result<&str, ExecError> {
    scratch.root().to_str().ok_or_else(|| {
        ExecError(format!(
            "scratch root is not UTF-8: {}",
            scratch.root().display()
        ))
    })
}

fn path_text(path: &Path) -> Result<String, ExecError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| ExecError(format!("path is not UTF-8: {}", path.display())))
}

fn file_arg(globs: Globs, file: &str, cwd: &Path) -> String {
    if globs == Globs::Literal {
        return file.to_owned();
    }
    let escaped = literal_glob(file);
    if globs == Globs::Paths || escaped == file {
        return escaped;
    }
    Path::new(file)
        .strip_prefix(cwd)
        .ok()
        .and_then(Path::to_str)
        .map_or(escaped, literal_glob)
}

fn join_files(item: &str, files: &[String]) -> Option<String> {
    let start = item.find(FILES_JOINED)?;
    let after = start.saturating_add(FILES_JOINED.len());
    let tail = item.get(after..)?;
    let close = tail.find('}')?;
    let separator = tail.get(..close)?;
    let rest = tail.get(close.saturating_add(1)..)?;
    let head = item.get(..start)?;
    Some(format!("{head}{}{rest}", files.join(separator)))
}

pub(crate) fn file_units(file: &str, lists_dirs: bool) -> (usize, usize) {
    let (bytes, units) = argv_units(&[file.to_owned()]);
    if !lists_dirs {
        return (bytes, units);
    }
    let quoted = quoted_parent_dirs([Path::new(file)]).unwrap_or_default();
    let (dir_bytes, dir_units) = argv_units(&[format!("{quoted}, ")]);
    (
        bytes.saturating_add(dir_bytes),
        units.saturating_add(dir_units),
    )
}

fn argv_units(argv: &[String]) -> (usize, usize) {
    argv.iter().fold((0, 0), |(bytes, units), arg| {
        (
            bytes.saturating_add(arg.len()).saturating_add(1),
            units
                .saturating_add(arg.encode_utf16().count())
                .saturating_add(1),
        )
    })
}

// Why: Node finds the dependencies of a package beside the real folder of the package, which a copy does not have. A folder without a package.json, such as the $app that SvelteKit generates, names the files of the project beside it, which only a copy has.
fn is_package(rel: &str, path: &Path) -> bool {
    rel.split('/').any(|part| part == "node_modules") && path.join("package.json").is_file()
}

fn package_store(rel: &str, path: &Path) -> Option<(String, PathBuf)> {
    const MODULES: &str = "node_modules";
    const STORE: &str = ".aspect_rules_js";
    let at = rel.rfind(MODULES)? + MODULES.len();
    let modules = path
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == MODULES))?;
    Some((format!("{}/{STORE}", rel.get(..at)?), modules.join(STORE)))
}

fn tool_files(stage: &Stage) -> Result<Vec<(String, PathBuf)>, ExecError> {
    let mut out = Vec::with_capacity(stage.tool_files.len());
    for pair in &stage.tool_files {
        let (rel, path) = (&pair.0, Path::new(&pair.1));
        if is_package(rel, path) {
            out.push((rel.clone(), path.to_path_buf()));
            continue;
        }
        let files = dx_tool_sys::tree::files_as(rel, path).map_err(|err| {
            failed(
                &stage.tool,
                format!("cannot stage tool file {rel:?}: {err}"),
            )
        })?;
        out.extend(files);
    }
    Ok(out)
}

fn read_files(
    mappings: &BTreeMap<String, String>,
    role: &str,
) -> Result<BTreeMap<String, Vec<u8>>, ExecError> {
    mappings
        .iter()
        .map(|(rel, exec)| {
            let bytes = fs::read(exec)
                .map_err(|err| ExecError(format!("cannot read {role}{rel:?}: {err}")))?;
            Ok((rel.clone(), bytes))
        })
        .collect()
}

fn read_texts(mappings: &BTreeMap<String, String>) -> Result<Texts, ExecError> {
    read_files(mappings, "")?
        .into_iter()
        .map(|(rel, bytes)| {
            let text = String::from_utf8(bytes)
                .map_err(|err| ExecError(format!("{rel:?} is not UTF-8: {err}")))?;
            Ok((rel, text))
        })
        .collect()
}

struct Held(fs::File);

impl Drop for Held {
    fn drop(&mut self) {
        drop(self.0.unlock());
    }
}

fn held(tool: &str, path: &str) -> Result<Option<Held>, ExecError> {
    if path.is_empty() {
        return Ok(None);
    }
    fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .and_then(|file| file.lock().map(|()| Some(Held(file))))
        .map_err(|err| failed(tool, format!("lock {path}: {err}")))
}

#[inline]
pub(crate) fn execute(
    plan: &Plan,
    exec_root: &Path,
    scratch_parent: &Path,
    timeout: Duration,
    host: Option<&dyn Host>,
) -> Result<Capture, ExecError> {
    execute_on(Os::HOST, plan, exec_root, scratch_parent, timeout, host)
}

pub(crate) fn execute_on(
    os: Os,
    plan: &Plan,
    exec_root: &Path,
    scratch_parent: &Path,
    timeout: Duration,
    host: Option<&dyn Host>,
) -> Result<Capture, ExecError> {
    let initial = read_texts(&plan.sources)?;
    let engine = Engine {
        context: read_files(&plan.context, "context ")?,
        exec_root: exec_root.to_path_buf(),
        host,
        initial: &initial,
        os,
        plan,
        scratch_parent: scratch_parent.to_path_buf(),
        timeout,
        tool_files: plan
            .stages
            .iter()
            .map(tool_files)
            .collect::<Result<_, _>>()?,
    };
    let mut runs = Vec::new();
    let clean = engine.check_all(&initial, false, &mut runs)?;
    let (terminal, rounds, convergence) = engine.converge(&initial, &clean)?;
    if terminal != initial {
        let _rechecked = engine.check_all(&terminal, true, &mut runs)?;
    }
    let changed = terminal
        .into_iter()
        .filter(|pair| initial.get(&pair.0) != Some(&pair.1))
        .collect();
    Ok(Capture {
        changed,
        convergence,
        rounds,
        runs,
    })
}

fn extract_semanticdb(jar: &Path, into: &Path) -> Result<(), String> {
    dx_tool_sys::fs::remove_tree(into).map_err(|err| err.to_string())?;
    semanticdb::extract(jar, into, semanticdb::Limits::DEFAULT)
}

pub(crate) fn without_verbatim(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(plain) if !plain.starts_with("UNC\\") => PathBuf::from(plain),
        _ => path,
    }
}

fn time_limit(tool: &str, limit: Duration) -> Duration {
    if tool == "jet" {
        limit.saturating_mul(5)
    } else {
        limit
    }
}

const fn enforced_argv_limit(os: Os, limit: Option<u64>) -> Option<u64> {
    if os.is_windows() { limit } else { None }
}

const fn inherits_host_env(os: Os) -> bool {
    os.is_windows()
}

const fn uses_short_tmp(os: Os, requested: bool) -> bool {
    requested && os.is_unix()
}

#[cfg(test)]
mod os_tests {
    use super::{enforced_argv_limit, inherits_host_env, time_limit, uses_short_tmp};
    use crate::Os;

    const ALL: [Os; 3] = [Os::Linux, Os::Macos, Os::Windows];

    #[test]
    fn jet_compiles_the_whole_package_so_it_gets_longer_than_other_tools() {
        let base = core::time::Duration::from_secs(1);
        assert!(time_limit("jet", base) > base);
        assert_eq!(time_limit("ruff", base), base);
    }

    #[test]
    fn argv_limit_is_enforced_only_on_windows() {
        for (os, want) in [(Os::Linux, None), (Os::Macos, None), (Os::Windows, Some(7))] {
            assert_eq!(enforced_argv_limit(os, Some(7)), want, "{os:?}");
        }
        for os in ALL {
            assert_eq!(enforced_argv_limit(os, None), None, "{os:?}");
        }
    }

    #[test]
    fn host_env_is_inherited_only_on_windows() {
        for (os, want) in [(Os::Linux, false), (Os::Macos, false), (Os::Windows, true)] {
            assert_eq!(inherits_host_env(os), want, "{os:?}");
        }
    }

    #[test]
    fn short_tmp_needs_a_request_and_a_unix_host() {
        for (os, requested, want) in [
            (Os::Linux, true, true),
            (Os::Linux, false, false),
            (Os::Macos, true, true),
            (Os::Macos, false, false),
            (Os::Windows, true, false),
            (Os::Windows, false, false),
        ] {
            assert_eq!(uses_short_tmp(os, requested), want, "{os:?} {requested}");
        }
    }
}
