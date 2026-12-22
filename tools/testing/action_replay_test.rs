#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    use dx_apple_ops::xcode::{APPLICATIONS, XCODE_SELECT, XCRUN, developer_dir};
    use dx_os_sys_core::fs::{is_link, link_dir, link_file};
    use dx_process_core::capture::run_checked;
    use serde_json::{Map, Value};
    use std::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::fs;
    use std::io::{self, Write as _};
    use std::iter;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    type Outputs = BTreeMap<String, Vec<u8>>;

    type Compared = Result<[Outputs; 2], String>;

    const PARTS: usize = 4;

    fn text(value: &Value) -> String {
        value.as_str().unwrap_or_default().to_owned()
    }

    fn list(value: &Value) -> &[Value] {
        value.as_array().map_or(&[], Vec::as_slice)
    }

    fn link(source: &Path, dest: &Path) -> io::Result<()> {
        if source.is_dir() {
            fs::create_dir_all(dest)?;
            for entry in fs::read_dir(source)? {
                let entry = entry?;
                link(&entry.path(), &dest.join(entry.file_name()))?;
            }
            return Ok(());
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        if dest.exists() {
            return Ok(());
        }
        link_file(&fs::canonicalize(source)?, dest)
    }

    // Why: Bazel stages a source directory as one link, and the macOS SDK that every C++ and Rust action reads holds thousands of files.
    fn link_input(source: &Path, dest: &Path) -> io::Result<()> {
        if !source.is_dir() {
            return link(source, dest);
        }
        let real = fs::canonicalize(source)?;
        if fs::canonicalize(dest).is_ok_and(|staged| staged == real) {
            return Ok(());
        }
        if dest.exists() {
            for entry in fs::read_dir(&real)? {
                let entry = entry?;
                link_input(&entry.path(), &dest.join(entry.file_name()))?;
            }
            return Ok(());
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        link_dir(&real, dest)
    }

    // Why: a tool that resolves links sees the same source path in every sandbox of one checkout, so only a copy shows an output that depends on where the checkout is.
    fn stage_input(exec_path: &str, source: &Path, dest: &Path) -> io::Result<()> {
        if exec_path.starts_with("bazel-out/") {
            return link(source, dest);
        }
        if exec_path.starts_with("external/") || source.is_dir() {
            return link_input(source, dest);
        }
        if dest.exists() {
            return Ok(());
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, dest).map(drop)
    }

    fn copy_input(source: &Path, dest: &Path) -> io::Result<()> {
        if source.is_dir() {
            dx_testing::copy_tree(source, dest);
            return Ok(());
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, dest).map(drop)
    }

    fn read_output(path: &Path, name: String, outputs: &mut Outputs) -> io::Result<()> {
        if !path.is_dir() {
            let _new = outputs.insert(name, fs::read(path)?);
            return Ok(());
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let child = format!("{name}/{}", entry.file_name().to_string_lossy());
            read_output(&entry.path(), child, outputs)?;
        }
        Ok(())
    }

    fn mapped(path: &str, strip: bool) -> String {
        match path
            .strip_prefix("bazel-out/")
            .and_then(|rest| rest.split_once('/'))
        {
            Some((_, tail)) if strip => format!("bazel-out/cfg/{tail}"),
            _ => path.to_owned(),
        }
    }

    fn stage_trees(action: &Value, tools: &Value, root: &Path, strip: bool) -> Result<(), String> {
        for tree in list(&action["runfiles_trees"]) {
            let tool = text(tree);
            let executable = list(&action["inputs"])
                .iter()
                .find(|input| text(&input[1]) == tool)
                .map(|input| mapped(&text(&input[0]), strip))
                .ok_or_else(|| format!("{tool} is not an input"))?;
            let base = root.join(format!("{executable}.runfiles"));
            for path in list(&tools[&tool]) {
                let path = text(path);
                let source = dx_testing::rlocation(&path).map_err(|err| err.to_string())?;
                link(&source, &base.join(&path)).map_err(|err| format!("stage {path}: {err}"))?;
            }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn xcode_query(developer_dir: Option<&str>, args: &[&str]) -> Result<String, String> {
        static ANSWERS: Mutex<BTreeMap<Vec<String>, String>> = Mutex::new(BTreeMap::new());
        let key: Vec<String> = developer_dir
            .iter()
            .chain(args)
            .map(|&part| part.to_owned())
            .collect();
        let mut answers = ANSWERS.lock().map_err(|err| err.to_string())?;
        if let Some(answer) = answers.get(&key) {
            return Ok(answer.clone());
        }
        let (program, rest) = args.split_first().ok_or("empty Xcode query")?;
        let variable = developer_dir.map(|dir| ("DEVELOPER_DIR", dir));
        let mut command = Command::new(program);
        let _command = command.args(rest).envs(variable);
        let output =
            run_checked(&mut command, dx_test_wait::time_left()).map_err(|err| err.to_string())?;
        let answer = output.stdout_text().trim().to_owned();
        let _previous = answers.insert(key, answer.clone());
        Ok(answer)
    }

    #[cfg(target_os = "macos")]
    fn developer_dir_of(version: &str) -> Result<String, String> {
        let selected = xcode_query(None, &[XCODE_SELECT, "--print-path"])?;
        developer_dir(version, Some(&selected), Path::new(APPLICATIONS))
            .map(|dir| dir.display().to_string())
            .map_err(|failure| failure.message)
    }

    fn runs_xcode_tool(argv: &[String]) -> bool {
        argv.iter().any(|arg| arg.contains("__BAZEL_XCODE_"))
    }

    #[cfg(not(target_os = "macos"))]
    fn xcode_env(
        vars: &Map<String, Value>,
        argv: &[String],
    ) -> Result<Vec<(&'static str, String)>, String> {
        if vars.contains_key("XCODE_VERSION_OVERRIDE") || runs_xcode_tool(argv) {
            return Err("the action needs Xcode, which only macOS has".to_owned());
        }
        Ok(Vec::new())
    }

    #[cfg(target_os = "macos")]
    fn xcode_env(
        vars: &Map<String, Value>,
        argv: &[String],
    ) -> Result<Vec<(&'static str, String)>, String> {
        let mut env = Vec::new();
        let xcode_tool = runs_xcode_tool(argv);
        let developer_dir = match vars.get("XCODE_VERSION_OVERRIDE") {
            Some(version) => developer_dir_of(&text(version))?,
            None if xcode_tool => xcode_query(None, &[XCODE_SELECT, "--print-path"])?,
            None => return Ok(env),
        };
        let sdk = match (
            vars.get("APPLE_SDK_PLATFORM"),
            vars.get("APPLE_SDK_VERSION_OVERRIDE"),
        ) {
            (Some(platform), Some(version)) => Some(format!(
                "{}{}",
                text(platform).to_ascii_lowercase(),
                text(version)
            )),
            _ => xcode_tool.then(|| "macosx".to_owned()),
        };
        if let Some(sdk) = sdk {
            let query = [XCRUN, "--sdk", &sdk, "--show-sdk-path"];
            let sdkroot = xcode_query(Some(&developer_dir), &query)?;
            env.push(("SDKROOT", sdkroot));
        }
        if xcode_tool && !vars.contains_key("ZERO_AR_DATE") {
            env.push(("ZERO_AR_DATE", "1".to_owned()));
        }
        env.push(("DEVELOPER_DIR", developer_dir));
        Ok(env)
    }

    fn count(spec: &Map<String, Value>, key: &str) -> Result<usize, String> {
        spec.get(key)
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| format!("param_file.{key} is not a count"))
    }

    struct Base(PathBuf);

    #[cfg(windows)]
    impl Drop for Base {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.0));
        }
    }

    #[cfg(windows)]
    fn short_base(scratch: &Path, part: usize) -> Base {
        let volume = scratch.ancestors().last().unwrap_or(scratch);
        let base = volume.join(format!("dxr{}p{part}", std::process::id()));
        fs::create_dir_all(&base).unwrap_or_else(|err| panic!("create {}: {err}", base.display()));
        Base(base)
    }

    #[cfg(not(windows))]
    fn short_base(scratch: &Path, _part: usize) -> Base {
        Base(scratch.to_path_buf())
    }

    fn staged_program(root: &Path, program: &str) -> PathBuf {
        let staged = root.join(program);
        let mut exe = staged.clone().into_os_string();
        exe.push(env::consts::EXE_SUFFIX);
        [staged, PathBuf::from(exe)]
            .into_iter()
            .find(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from(program))
    }

    #[cfg(unix)]
    fn program_command(root: &Path, program: &str) -> Command {
        let mut command = Command::new(staged_program(root, program));
        let _named = std::os::unix::process::CommandExt::arg0(&mut command, program);
        command
    }

    #[cfg(not(unix))]
    fn program_command(root: &Path, program: &str) -> Command {
        Command::new(staged_program(root, program))
    }

    fn replay(
        action: &Value,
        manifest: &Value,
        root: &Path,
        repositories: Option<&Path>,
    ) -> Result<Outputs, String> {
        let tools = &manifest["tools"];
        let staged = text(&manifest["staged"]);
        let argv: Vec<String> = list(&action["argv"]).iter().map(text).collect();
        let strip = argv.iter().any(|arg| arg.contains("bazel-out/cfg/"));
        for input in list(&action["inputs"]) {
            let exec_path = text(&input[0]);
            let path = mapped(&exec_path, strip);
            let source = dx_testing::rlocation(&format!("{staged}/{exec_path}"))
                .map_err(|err| err.to_string())?;
            let source = match repositories {
                Some(dir) if exec_path.starts_with("external/") => {
                    let copy = dir.join(&exec_path);
                    copy_input(&source, &copy).map_err(|err| format!("copy {exec_path}: {err}"))?;
                    copy
                }
                _ => source,
            };
            let dest = root.join(&path);
            stage_input(&exec_path, &source, &dest)
                .map_err(|err| format!("stage {path}: {err}"))?;
        }
        stage_trees(action, tools, root, strip)?;
        let outputs: Vec<(String, String)> = list(&action["outputs"])
            .iter()
            .map(|out| {
                let exec_path = text(&out[0]);
                let path = mapped(&exec_path, strip);
                (exec_path, path)
            })
            .collect();
        for (declared, (_, out)) in list(&action["outputs"]).iter().zip(&outputs) {
            let path = root.join(out);
            let is_directory = declared[1].as_bool().unwrap_or_default();
            if let Some(dir) = path.ancestors().nth(usize::from(!is_directory)) {
                fs::create_dir_all(dir).map_err(|err| format!("{out}: {err}"))?;
            }
        }
        let (program, rest) = argv.split_first().ok_or("empty argv")?;
        let mut command = program_command(root, program);
        let tmp = root.join("tmp");
        fs::create_dir_all(&tmp).map_err(|err| format!("{}: {err}", tmp.display()))?;
        let _unused = command
            .current_dir(root)
            .env_clear()
            .envs(["TMPDIR", "TMP", "TEMP"].map(|key| (key, &tmp)));
        match action["param_file"].as_object() {
            Some(spec) => {
                let head = count(spec, "head")?;
                let tail = count(spec, "tail")?;
                let body_len = rest
                    .len()
                    .checked_sub(head + tail)
                    .ok_or("argv is shorter than its param file frame")?;
                let (before, remainder) = rest.split_at(head);
                let (body, after) = remainder.split_at(body_len);
                fs::write(root.join("replay.params"), body.join("\n"))
                    .map_err(|err| format!("write params: {err}"))?;
                let prefix = spec.get("prefix").map_or_else(String::new, text);
                let _framed = command
                    .args(before)
                    .arg(format!("{prefix}replay.params"))
                    .args(after);
            }
            None => {
                let _args = command.args(rest);
            }
        }
        let no_vars = Map::new();
        let vars = action["env"].as_object().unwrap_or(&no_vars);
        let _env = command.envs(vars.iter().map(|(key, value)| (key, text(value))));
        let _xcode = command.envs(xcode_env(vars, &argv)?);
        let _ran =
            run_checked(&mut command, dx_test_wait::time_left()).map_err(|err| err.to_string())?;
        let mut written = Outputs::new();
        for (exec_path, out) in outputs {
            read_output(&root.join(&out), exec_path, &mut written)
                .map_err(|err| format!("{out}: {err}"))?;
        }
        Ok(written)
    }

    // Why: Bazel links a repository file to the place the repository cache holds it, and a tool that resolves its own path can write that place into an output.
    fn replay_twice(action: &Value, manifest: &Value, root: &Path) -> Compared {
        let (linked, moved) = thread::scope(|scope| {
            let linked = scope.spawn(|| replay(action, manifest, &root.join("linked"), None));
            let repositories = root.join("repositories");
            let moved = replay(action, manifest, &root.join("moved"), Some(&repositories));
            (linked.join().unwrap(), moved)
        });
        Ok([linked?, moved?])
    }

    fn compared(action: &Value, manifest: &Value, root: &Path) -> Compared {
        if relocated(manifest) {
            return replay_twice(action, manifest, root);
        }
        let replayed = replay(action, manifest, root, None)?;
        let bazel = replayed
            .keys()
            .map(|path| built(manifest, path).map(|bytes| (path.clone(), bytes)))
            .collect::<Result<Outputs, String>>()?;
        Ok([bazel, replayed])
    }

    fn relocated(manifest: &Value) -> bool {
        manifest["relocated"].as_bool().unwrap_or_default()
    }

    fn config_stripped(bytes: &[u8]) -> Vec<u8> {
        const OUT: &[u8] = b"bazel-out/";
        let mut stripped = Vec::with_capacity(bytes.len());
        let mut rest = bytes;
        while let Some(at) = rest.windows(OUT.len()).position(|window| window == OUT) {
            let (head, tail) = rest.split_at(at + OUT.len());
            stripped.extend_from_slice(head);
            rest = tail;
            if let Some(end) = rest
                .iter()
                .position(|&byte| byte == b'/' || byte.is_ascii_whitespace())
                .filter(|&end| rest[end] == b'/')
            {
                stripped.extend_from_slice(b"cfg");
                rest = &rest[end..];
            }
        }
        stripped.extend_from_slice(rest);
        stripped
    }

    fn same_output(expected: &[u8], replayed: &[u8]) -> bool {
        expected == replayed || config_stripped(expected) == config_stripped(replayed)
    }

    fn different([expected, replayed]: &[Outputs; 2]) -> Vec<&String> {
        let paths: BTreeSet<&String> = expected.keys().chain(replayed.keys()).collect();
        paths
            .into_iter()
            .filter(|path| {
                !matches!(
                    (expected.get(*path), replayed.get(*path)),
                    (Some(left), Some(right)) if same_output(left, right)
                )
            })
            .collect()
    }

    fn built(manifest: &Value, exec_path: &str) -> Result<Vec<u8>, String> {
        let staged = text(&manifest["staged"]);
        let path = dx_testing::rlocation(&format!("{staged}/{exec_path}"))
            .map_err(|err| err.to_string())?;
        fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))
    }

    fn keep_pair(dir: &Path, path: &str, outputs: &[Outputs; 2]) {
        let name = Path::new(path).file_name().unwrap_or_default();
        for (side, files) in ["expected", "replayed"].into_iter().zip(outputs) {
            let Some(bytes) = files.get(path) else {
                continue;
            };
            let dest = dir.join(side);
            fs::create_dir_all(&dest).unwrap();
            fs::write(dest.join(name), bytes).unwrap();
        }
    }

    fn part_of(manifest: &Value, key: &str, part: usize) -> Vec<Value> {
        list(&manifest[key])
            .iter()
            .skip(part)
            .step_by(PARTS)
            .cloned()
            .collect()
    }

    fn replay_part(part: usize) {
        let key = dx_testing::rlocation_key(&env::var("DX_REPLAY_MANIFEST").unwrap());
        let manifest: Value =
            serde_json::from_slice(&fs::read(dx_testing::rlocation(&key).unwrap()).unwrap())
                .unwrap();
        assert!(
            !list(&manifest["actions"]).is_empty(),
            "the manifest holds no action to replay"
        );
        let skipped = part_of(&manifest, "skipped", part);
        for item in &skipped {
            writeln!(
                io::stdout(),
                "not replayed: {} {} {}: {}",
                text(&item["label"]),
                text(&item["mnemonic"]),
                text(&item["output"]),
                text(&item["reason"])
            )
            .unwrap();
        }
        let replay_scratch = dx_test_scratch::tempdir("replay");
        let base = short_base(replay_scratch.path(), part);
        let scratch = base.0.as_path();
        let actions = part_of(&manifest, "actions", part);
        let jobs = actions.len();
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<Option<Compared>>> =
            Mutex::new(iter::repeat_n(None, jobs).collect());
        let workers = thread::available_parallelism().map_or(1, usize::from);
        thread::scope(|scope| {
            for _ in 0..workers.min(jobs) {
                let _handle = scope.spawn(|| {
                    loop {
                        let job = next.fetch_add(1, Ordering::Relaxed);
                        if job >= jobs {
                            break;
                        }
                        let root = scratch.join(job.to_string());
                        let done = compared(&actions[job], &manifest, &root);
                        results.lock().unwrap()[job] = Some(done);
                    }
                });
            }
        });
        let mut done = results.into_inner().unwrap().into_iter();
        let kept = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from);
        let mut problems = Vec::new();
        let expected = if relocated(&manifest) {
            "the output of the same action with its repositories elsewhere"
        } else {
            "the output Bazel wrote"
        };
        for (index, action) in actions.iter().enumerate() {
            let name = format!("{} {}", text(&action["label"]), text(&action["mnemonic"]));
            let outputs = match done.next().flatten().unwrap() {
                Ok(outputs) => outputs,
                Err(err) => {
                    problems.push(format!("{name}: {err}"));
                    continue;
                }
            };
            for path in different(&outputs) {
                problems.push(format!("{name}: {path} differs from {expected}"));
                if let Some(dir) = &kept {
                    let number = index * PARTS + part;
                    keep_pair(&dir.join(number.to_string()), path, &outputs);
                }
            }
        }
        writeln!(
            io::stdout(),
            "replayed {} actions, {} not replayed",
            actions.len(),
            skipped.len()
        )
        .unwrap();
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn a_path_mapped_output_matches_its_unmapped_replay() {
        let bazel = b"bazel-out/cfg/bin/a.o: \\\n  bazel-out/cfg/bin/x/y.h\n";
        let replayed = b"bazel-out/k8-fastbuild/bin/a.o: \\\n  bazel-out/k8-opt-ST-1/bin/x/y.h\n";
        assert!(same_output(bazel, replayed));
        assert!(!same_output(
            b"bazel-out/cfg/bin/a.o",
            b"bazel-out/cfg/bin/b.o"
        ));
        assert_eq!(
            config_stripped(b"bazel-out/ bazel-out/k8"),
            b"bazel-out/ bazel-out/k8"
        );
    }

    #[test]
    fn an_output_only_one_run_wrote_is_different() {
        let run = |files: &[(&str, &str)]| -> Outputs {
            files
                .iter()
                .map(|&(path, bytes)| (path.to_owned(), bytes.as_bytes().to_vec()))
                .collect()
        };
        let runs = [
            run(&[("same", "a"), ("changed", "a"), ("first", "a")]),
            run(&[("same", "a"), ("changed", "b"), ("second", "a")]),
        ];
        assert_eq!(different(&runs), ["changed", "first", "second"]);
    }

    #[test]
    fn a_source_directory_is_one_link_beside_the_inputs_inside_it() {
        let scratch = dx_test_scratch::tempdir("replay-link");
        let files = ["sdk/lib/c.h", "sdk/usr/a.h", "sdk/usr/c++/b.h"];
        let source = scratch.path().join("source");
        for name in files {
            dx_testing::write(&source.join(name), name);
        }
        for (case, inputs, whole) in [
            ("outer_first", ["sdk", "sdk/usr/c++"], "sdk"),
            ("directory_first", ["sdk/usr/c++", "sdk"], "sdk/lib"),
            ("file_first", ["sdk/usr/a.h", "sdk"], "sdk/lib"),
        ] {
            let root = scratch.path().join(case);
            for input in inputs {
                link_input(&source.join(input), &root.join(input)).unwrap();
            }
            for name in files {
                assert_eq!(fs::read_to_string(root.join(name)).unwrap(), name, "{case}");
            }
            assert!(is_link(&root.join(whole)), "{case}: {whole} is one link");
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_a_workspace_source_is_a_copy() {
        let scratch = dx_test_scratch::tempdir("replay-stage");
        let root = scratch.path().join("root");
        for (exec_path, linked) in [
            ("pkg/a.txt", false),
            ("external/repo/a.txt", true),
            ("bazel-out/cfg/bin/a.txt", true),
        ] {
            let source = scratch.path().join("source").join(exec_path);
            dx_testing::write(&source, exec_path);
            let dest = root.join(exec_path);
            stage_input(exec_path, &source, &dest).unwrap();
            assert_eq!(fs::read_to_string(&dest).unwrap(), exec_path);
            assert_eq!(is_link(&dest), linked, "{exec_path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_staged_program_runs_under_the_path_bazel_gives_it() {
        let scratch = dx_test_scratch::tempdir("replay-program");
        let root = scratch.path();
        let program = "external/tool/bin/sh";
        link(Path::new("/bin/sh"), &root.join(program)).unwrap();
        let mut command = program_command(root, program);
        let _command = command.current_dir(root).args(["-c", "echo \"$0\""]);
        let output = run_checked(&mut command, dx_test_wait::time_left()).unwrap();
        assert_eq!(output.stdout_text().trim(), program);
    }

    #[test]
    fn the_first_part_writes_the_bytes_bazel_wrote() {
        replay_part(0);
    }

    #[test]
    fn the_second_part_writes_the_bytes_bazel_wrote() {
        replay_part(1);
    }

    #[test]
    fn the_third_part_writes_the_bytes_bazel_wrote() {
        replay_part(2);
    }

    #[test]
    fn the_fourth_part_writes_the_bytes_bazel_wrote() {
        replay_part(3);
    }
}
