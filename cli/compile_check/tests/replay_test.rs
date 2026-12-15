use dx_testing::path_text;
use std::env;
use std::fmt::Debug;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Env {
    me: String,
    tmp: PathBuf,
}

impl Env {
    fn path(&self, name: &str) -> String {
        path_text(&self.tmp.join(name))
    }

    fn read(&self, name: &str) -> Result<String, String> {
        read(&self.tmp.join(name))
    }

    fn run(&self, name: &str, options: &[&str], steps: &[&[&str]]) -> i32 {
        let mut args = vec![
            self.path(&format!("{name}.log")),
            self.path(&format!("{name}.exit")),
        ];
        args.extend(options.iter().map(|&option| option.to_owned()));
        args.push("--".to_owned());
        for (index, step) in steps.iter().enumerate() {
            if index > 0 {
                args.push("--dx-next--".to_owned());
            }
            args.push(self.me.clone());
            args.push("--fake".to_owned());
            args.extend(step.iter().map(|&part| part.to_owned()));
        }
        dx_compile_check::run_process(&args)
    }
}

fn fake(args: &[String]) -> Result<ExitCode, String> {
    let mut stderr = io::stderr();
    let log = args.first().ok_or("fake needs a log line")?;
    writeln!(stderr, "{log}").map_err(|error| format!("write stderr: {error}"))?;
    if let Some(file) = args.get(2usize).filter(|name| !name.is_empty()) {
        match fs::read(file) {
            Ok(bytes) => stderr
                .write_all(&bytes)
                .map_err(|error| format!("write stderr: {error}"))?,
            Err(error) => writeln!(stderr, "{file}: {error}")
                .map_err(|write_error| format!("write stderr: {write_error}"))?,
        }
    }
    let code_text = args.get(1usize).ok_or("fake needs an exit code")?;
    let code: u8 = code_text
        .parse()
        .map_err(|error| format!("exit code: {error}"))?;
    Ok(ExitCode::from(code))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let result = match args.get(1usize).map(String::as_str) {
        Some("--fake") => fake(args.get(2usize..).unwrap_or_default()),
        _ => replay().map(|()| ExitCode::SUCCESS),
    };
    result.unwrap_or_else(|error| {
        drop(writeln!(io::stderr(), "replay_test: {error}"));
        ExitCode::FAILURE
    })
}

fn read(path: &Path) -> Result<String, String> {
    let text =
        fs::read_to_string(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    Ok(text.trim_end_matches('\n').to_owned())
}

fn ensure_eq<A, E>(actual: &A, expected: &E, what: &str) -> Result<(), String>
where
    A: PartialEq<E> + Debug,
    E: Debug,
{
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{what}: left {actual:?}, right {expected:?}"))
    }
}

fn aliases(env: &Env) -> Result<(), String> {
    let _unused = env.run(
        "c",
        &[
            "--alias",
            "bazel-out/k8/bin/p/__obazl/M.ml",
            "p/m.ml",
            "--alias",
            "a.b[1]*",
            "X",
        ],
        &[&[
            "File \"bazel-out/k8/bin/p/__obazl/M.ml\", line 2, a.b[1]* and aXb",
            "1",
        ]],
    );
    ensure_eq(
        &env.read("c.log")?,
        &"File \"p/m.ml\", line 2, X and aXb",
        "aliases are fixed strings",
    )?;
    Ok(())
}

fn appends(env: &Env) -> Result<(), String> {
    fs::write(env.tmp.join("flags"), "-a\n-b\n")
        .map_err(|error| format!("write flags: {error}"))?;
    let flags = env.path("flags");
    let flags_out = env.path("flags.out");
    ensure_eq(
        &env.run(
            "d",
            &[
                "--append", "4", &flags_out, "--line", "-c", "--line", "-d e",
            ],
            &[&["x", "0", &flags]],
        ),
        &0i32,
        "append exits 0",
    )?;
    ensure_eq(&env.read("flags")?, &"-a\n-b", "the original is unchanged")?;
    ensure_eq(
        &env.read("flags.out")?,
        &"-a\n-b\n-c\n-d e",
        "append adds one line per flag",
    )?;
    ensure_eq(
        &env.read("d.log")?,
        &"x\n-a\n-b\n-c\n-d e",
        "the step reads the copy",
    )?;

    let none_out = env.path("none.out");
    let missing = env.path("missing");
    let _unused = env.run(
        "e",
        &["--append", "4", &none_out, "--line", "-c"],
        &[&["x", "0", &missing]],
    );
    ensure_eq(
        &env.read("e.exit")?,
        &"2",
        "missing append source is an error",
    )?;
    ensure_eq(
        &env.read("e.log")?,
        &"compile_check: no file at argv[4] to append to",
        "the error names the missing source",
    )?;
    Ok(())
}

fn scratch_replays(env: &Env) -> Result<(), String> {
    let dir = env.path("h/scratch");
    ensure_eq(
        &env.run("h", &["--scratch", &dir], &[&["x", "0"]]),
        &0i32,
        "a scratch replay exits 0",
    )?;
    ensure_eq(
        &env.tmp.join("h/scratch").is_dir(),
        &true,
        "the replay creates the scratch directory",
    )?;
    ensure_eq(&env.read("h.log")?, &"x", "the step runs")?;

    fs::write(env.tmp.join("blocker"), "").map_err(|error| format!("write blocker: {error}"))?;
    let blocked = env.path("blocker/scratch");
    let _unused = env.run("i", &["--scratch", &blocked], &[&["step ran", "0"]]);
    ensure_eq(
        &env.read("i.exit")?,
        &"2",
        "an uncreatable scratch is an error",
    )?;
    let log = env.read("i.log")?;
    ensure_eq(
        &(log.starts_with(&format!("compile_check: {blocked}: ")) && !log.contains("step ran")),
        &true,
        "the error names the scratch and no step runs",
    )?;
    Ok(())
}

fn basics(env: &Env) -> Result<(), String> {
    ensure_eq(
        &env.run("a", &[], &[&["one", "0"], &["two", "3"]]),
        &0i32,
        "the replay exits 0",
    )?;
    ensure_eq(&env.read("a.exit")?, &"3", "status is the last exit code")?;
    ensure_eq(&env.read("a.log")?, &"one\ntwo", "both steps log")?;

    let _unused = env.run("b", &[], &[&["one", "1"], &["two", "0"]]);
    ensure_eq(&env.read("b.exit")?, &"1", "first failure is the status")?;
    ensure_eq(&env.read("b.log")?, &"one", "later steps do not run")?;
    Ok(())
}

fn failures(env: &Env) -> Result<(), String> {
    ensure_eq(
        &env.run("f", &["--bogus"], &[&["x", "0"]]),
        &2i32,
        "unknown option must fail",
    )?;

    let unwritable = env.path("no/such/dir/g.log");
    ensure_eq(
        &dx_compile_check::run_process(&[
            unwritable,
            env.path("g.exit"),
            "--".to_owned(),
            env.me.clone(),
            "--fake".to_owned(),
            "x".to_owned(),
            "0".to_owned(),
        ]),
        &1i32,
        "an unwritable log fails the replay",
    )?;
    Ok(())
}

fn replay() -> Result<(), String> {
    let exe = env::current_exe().map_err(|error| format!("current exe: {error}"))?;
    let scratch = dx_test_scratch::tempdir("compile_check");
    let env = Env {
        me: path_text(&exe),
        tmp: scratch.path().to_path_buf(),
    };
    basics(&env)?;
    aliases(&env)?;
    appends(&env)?;
    scratch_replays(&env)?;
    failures(&env)?;
    writeln!(io::stdout(), "PASS").map_err(|error| format!("write stdout: {error}"))
}
