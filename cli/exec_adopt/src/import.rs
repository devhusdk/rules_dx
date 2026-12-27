use std::io::Write;
use std::path::Path;

use alloc::collections::BTreeSet;
use dx_adopt::SourceTree;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{
    check_stdout_write, emit_built, emit_event, emit_started, report_dx_error,
};
use dx_exec_reports::lock_tools::{self, Resolver};
use dx_families::Hub;
use dx_import::Imported;
use dx_output::{
    FileWrite, FinishedCounts, NoticeEvent, OutputMode, command_finished, notice_event,
    write_stderr, written_value,
};
use dx_plan::args::Invocation;
use dx_plan::resolve::QueryRunner;
use dx_process::Runner;
use dx_process_core::owned_dir::OwnedDir;
use dx_update::backend;
use std::env;
use std::fs;

use super::summaries_suppressed;

pub struct ImportEnv<'input> {
    pub err: &'input mut dyn Write,
    pub out: &'input mut dyn Write,
    pub query_runner: &'input dyn QueryRunner,
    pub root: &'input Path,
    pub runner: &'input dyn Runner,
}

impl std::fmt::Debug for ImportEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportEnv")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

struct Found<'hub> {
    files: Vec<String>,
    manifest: &'hub str,
    tool: &'hub str,
}

#[derive(Default)]
struct Done {
    failures: Vec<String>,
    notes: Vec<String>,
    wrote: Vec<String>,
}

fn found<'hub>(root: &Path, hubs: &'hub [Hub]) -> Result<Vec<Found<'hub>>, DxError> {
    let tree = SourceTree::settled(root);
    let mut all = Vec::new();
    for hub in hubs {
        let Some(import) = &hub.import else {
            continue;
        };
        if root.join(&hub.manifest).exists() {
            continue;
        }
        let files = dx_adopt::old_formats(&tree, &import.files)
            .map_err(|error| DxError::infra(error.to_string()))?;
        if !files.is_empty() {
            all.push(Found {
                files,
                manifest: &hub.manifest,
                tool: &import.tool,
            });
        }
    }
    Ok(all)
}

pub(super) fn planned(root: &Path, prefix: &str, hubs: &[Hub]) -> Result<Vec<String>, DxError> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let named = |path: &str| format!("{prefix}{path}");
    Ok(found(root, hubs)?
        .iter()
        .map(|import| {
            let files: Vec<String> = import.files.iter().map(|file| named(file)).collect();
            format!(
                "would import {} into {}",
                files.join(", "),
                named(import.manifest)
            )
        })
        .collect())
}

#[must_use]
pub fn execute_import(invocation: &Invocation, env: ImportEnv<'_>) -> i32 {
    import_with(invocation, env, dx_families::hubs())
}

fn import_with(invocation: &Invocation, env: ImportEnv<'_>, hubs: &[Hub]) -> i32 {
    let ImportEnv {
        err,
        out,
        query_runner,
        root,
        runner,
    } = env;
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_started(invocation, out) {
        return exit;
    }
    let imports = match found(root, hubs) {
        Ok(imports) => imports,
        Err(error) => {
            return report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &error);
        }
    };
    let mut done = Done::default();
    if !imports.is_empty() {
        done.run(invocation, root, runner, query_runner, &imports);
    }
    done.report(invocation, out, err)
}

impl Done {
    fn keep(&mut self, root: &Path, manifest: &str, imported: &Imported) -> Result<(), String> {
        let folder = manifest
            .rsplit_once('/')
            .map_or(String::new(), |(dir, _)| format!("{dir}/"));
        let extras = imported.extra.iter().map(|(name, text)| {
            let rel = format!("{folder}{name}");
            (rel, text)
        });
        for (rel, text) in extras.chain([(manifest.to_owned(), &imported.manifest)]) {
            let path = root.join(&rel);
            if path.exists() {
                self.notes.push(format!(
                    "{rel}: it exists; add what the import found by hand"
                ));
                continue;
            }
            path.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| dx_atomic_fs::write_atomic(&path, text.as_bytes()))
                .map_err(|error| format!("{rel}: {error}"))?;
            self.wrote.push(rel);
        }
        self.notes
            .extend(imported.unmoved.iter().map(ToString::to_string));
        Ok(())
    }

    fn report(self, invocation: &Invocation, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
        match self.print(invocation, out, err) {
            Err(exit) => exit,
            Ok(()) if self.failures.is_empty() => {
                if invocation.output == OutputMode::Json {
                    let created = u64::try_from(self.wrote.len()).unwrap_or(u64::MAX);
                    let counts = FinishedCounts {
                        changes: Some([created, 0]),
                        effects: Some([created, 0]),
                        ..FinishedCounts::default()
                    };
                    return emit_event(out, &command_finished(0, &counts))
                        .map_or_else(|exit| exit, |()| 0);
                }
                0
            }
            Ok(()) => report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::InitFailed,
                &DxError::failure(self.failures.join("\n")),
            ),
        }
    }

    fn print(
        &self,
        invocation: &Invocation,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> Result<(), i32> {
        if invocation.output == OutputMode::Json {
            for path in &self.wrote {
                emit_event(out, &written_value(path, FileWrite::Create))?;
            }
            for note in &self.notes {
                let notice = NoticeEvent::info(NoticeCode::InitImport, note.clone());
                emit_built(out, notice_event(&notice))?;
            }
            return Ok(());
        }
        for note in &self.notes {
            write_stderr(err, format_args!("dx: {note}\n"));
        }
        if !summaries_suppressed(invocation) {
            for path in &self.wrote {
                check_stdout_write(writeln!(out, "wrote {path}"))?;
            }
        }
        Ok(())
    }

    fn run(
        &mut self,
        invocation: &Invocation,
        root: &Path,
        runner: &dyn Runner,
        query_runner: &dyn QueryRunner,
        imports: &[Found<'_>],
    ) {
        let head = lock_tools::keep_analysis_state(invocation.bazel_head());
        let owned_env = backend::resolver_env(root, &head);
        let run_env: Vec<(&str, &str)> = owned_env
            .iter()
            .map(|pair| (pair.0.as_str(), pair.1.as_str()))
            .collect();
        let tools: BTreeSet<&str> = imports.iter().map(|import| import.tool).collect();
        let tools: Vec<&str> = tools.into_iter().collect();
        let ready = lock_tools::ready(query_runner, runner, root, &head, &run_env, &tools);
        for import in imports {
            let imported = match ready.get(import.tool) {
                Some(&Resolver::Incompatible) => Err(format!(
                    "{} is incompatible with this platform",
                    import.tool
                )),
                Some(Resolver::Unbuilt(detail)) => Err(detail.clone()),
                Some(Resolver::Built(launcher)) => {
                    let program = Program {
                        head: &head,
                        launcher: launcher.as_deref(),
                        run_env: &run_env,
                    };
                    program.run(root, runner, import)
                }
                None => Err(format!("{} was not built", import.tool)),
            };
            if let Err(detail) =
                imported.and_then(|result| self.keep(root, import.manifest, &result))
            {
                self.failures.push(format!(
                    "{} not imported into {}: {detail}",
                    import.files.join(", "),
                    import.manifest
                ));
            }
        }
    }
}

struct Program<'run> {
    head: &'run dx_process::BazelHead,
    launcher: Option<&'run str>,
    run_env: &'run [(&'run str, &'run str)],
}

impl Program<'_> {
    fn run(
        &self,
        root: &Path,
        runner: &dyn Runner,
        import: &Found<'_>,
    ) -> Result<Imported, String> {
        let scratch = OwnedDir::create(&env::temp_dir(), "dx-import")
            .map_err(|error| format!("scratch directory: {error}"))?;
        let result = scratch.path().join("import.json");
        let (Some(workspace), Some(result_path)) = (root.to_str(), result.to_str()) else {
            return Err("non-UTF-8 path".to_owned());
        };
        let mut words = vec!["--root", workspace, "--out", result_path];
        for file in &import.files {
            words.extend(["--file", file]);
        }
        let argv = lock_tools::run_argv(self.head, import.tool, self.launcher, &words);
        let mut run_env = self.run_env.to_vec();
        if self.launcher.is_some() {
            run_env.extend(lock_tools::launcher_env(workspace));
        }
        match runner.run_quietly(&argv, root, &run_env) {
            Ok(status) if status.code == Some(0i32) => {
                Imported::read(&result).map_err(|error| error.to_string())
            }
            Ok(status) => Err(format!(
                "{} exited {}",
                import.tool,
                lock_tools::exit_text(status.code)
            )),
            Err(error) => Err(format!("{}: {error}", import.tool)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Hub, ImportEnv, import_with, planned};
    use crate::test_support::{events_of_kind, invocation, json_events};
    use dx_families::Import;
    use dx_import::{Imported, Unmoved};
    use dx_plan::resolve::{QueryResult, QueryRunner};
    use dx_process::{ChildStatus, Runner};
    use dx_test_scratch::{TempDir, tempdir, write};
    use std::fs;
    use std::io;
    use std::path::Path;

    struct Adapter {
        fails: &'static str,
    }

    impl QueryRunner for Adapter {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: Vec::new(),
            })
        }
    }

    impl Runner for Adapter {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            let Some(at) = argv.iter().position(|arg| arg == "--out") else {
                return Ok(ChildStatus::exited(0));
            };
            if !self.fails.is_empty() && argv.iter().any(|arg| arg.contains(self.fails)) {
                return Ok(ChildStatus::exited(1));
            }
            let files: Vec<&str> = argv
                .iter()
                .zip(argv.iter().skip(1))
                .filter_map(|(flag, value)| (flag == "--file").then_some(value.as_str()))
                .collect();
            Imported {
                extra: [("notes.txt".to_owned(), "extra\n".to_owned())].into(),
                manifest: files.join("\n"),
                unmoved: vec![Unmoved {
                    file: files[0].to_owned(),
                    line: Some(4),
                    next: "write it by hand".to_owned(),
                    what: "a plugin".to_owned(),
                }],
            }
            .write(Path::new(&argv[at + 1]))
            .unwrap();
            Ok(ChildStatus::exited(0))
        }
    }

    fn hub(manifest: &str, files: &[&str], tool: &str) -> Hub {
        let mut hub = Hub::default();
        hub.manifest = manifest.to_owned();
        hub.import = Some(Import {
            files: files.iter().map(|file| (*file).to_owned()).collect(),
            tool: tool.to_owned(),
        });
        hub
    }

    fn hubs() -> Vec<Hub> {
        vec![
            hub("deps/one.toml", &["one.old"], "//one:import"),
            hub("two.toml", &["two.new", "two.old"], "//two:import"),
            hub("three.toml", &["three.old"], "//three:import"),
        ]
    }

    fn project(name: &str) -> TempDir {
        let dir = tempdir(name);
        for rel in [
            "one.old",
            "lib/one.old",
            "two.old",
            "two.new",
            "three.old",
            "three.toml",
        ] {
            write(dir.path(), rel, "old\n").unwrap();
        }
        dir
    }

    fn import(root: &Path, words: &[&str], fails: &'static str) -> (i32, String, String) {
        let adapter = Adapter { fails };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = import_with(
            &invocation(words),
            ImportEnv {
                err: &mut err,
                out: &mut out,
                query_runner: &adapter,
                root,
                runner: &adapter,
            },
            &hubs(),
        );
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn the_plan_names_each_file_and_the_manifest_it_goes_to() {
        let dir = project("dx-import-plan-");
        assert_eq!(
            planned(dir.path(), "app/", &hubs()).unwrap(),
            [
                "would import app/lib/one.old, app/one.old into app/deps/one.toml",
                "would import app/two.new into app/two.toml",
            ]
        );
    }

    #[test]
    fn an_import_writes_the_manifests_once_and_says_what_did_not_move() {
        let dir = project("dx-import-run-");
        let root = dir.path();
        let apply = ["init", "--apply"];
        let (code, out, err) = import(root, &apply, "");
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(
            out,
            "wrote deps/notes.txt\nwrote deps/one.toml\nwrote notes.txt\nwrote two.toml\n"
        );
        assert_eq!(
            err,
            "dx: lib/one.old:4: a plugin; write it by hand\ndx: two.new:4: a plugin; write it by hand\n"
        );
        for (rel, text) in [
            ("deps/one.toml", "lib/one.old\none.old"),
            ("two.toml", "two.new"),
            ("three.toml", "old\n"),
            ("one.old", "old\n"),
        ] {
            assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), text, "{rel}");
        }
        assert_eq!(
            import(root, &apply, ""),
            (0i32, String::new(), String::new())
        );
    }

    #[test]
    fn a_failed_import_writes_no_manifest_and_the_others_still_import() {
        let dir = project("dx-import-fail-");
        let root = dir.path();
        let (code, out, _) = import(root, &["init", "--apply", "--output=json"], "//one");
        assert_eq!(code, 1i32);
        assert!(!root.join("deps").exists());
        assert!(root.join("two.toml").exists());
        let events = json_events(&out);
        assert_eq!(events_of_kind(&events, "change").len(), 2);
        assert_eq!(events_of_kind(&events, "notice").len(), 1);
        assert_eq!(events_of_kind(&events, "error").len(), 1);
    }
}
