use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{self, Command, ExitCode};

const BEP_FLAG: &str = "--build_event_binary_file=";
const HOLD: &str = "--hold";
const CHECKED_OWNER: &str = r#"{"type":"RULE","rule":{"name":"//src:lib","ruleClass":"some_rule","attribute":[{"name":"tags","type":"STRING_LIST","stringListValue":["dx-has-checks","no-lint","no-typecheck"]}]}}
{"type":"RULE","rule":{"name":"//src:lib.format","ruleClass":"some_rule","attribute":[{"name":"tags","type":"STRING_LIST","stringListValue":["dx-check","dx-format","manual"]},{"name":"owner","type":"STRING","stringValue":"lib"},{"name":"target","type":"LABEL","stringValue":"//src:lib_upstream"}]}}
"#;

fn var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn probe(args: &[String]) -> io::Result<()> {
    let program = var("FAKE_PROBE").ok_or_else(|| io::Error::other("FAKE_PROBE is not set"))?;
    let _exit = Command::new(program).args(args).spawn()?.wait()?;
    Ok(())
}

fn beside_log(suffix: &str) -> Option<String> {
    var("FAKE_LOG").map(|log| format!("{log}{suffix}"))
}

#[cfg(unix)]
fn cancel_arg() -> Option<String> {
    var("FAKE_CANCEL").map(|signo| {
        format!(
            "--signal-group-of={}:{signo}",
            std::os::unix::process::parent_id()
        )
    })
}

#[cfg(not(unix))]
fn cancel_arg() -> Option<String> {
    None
}

fn started_args() -> Vec<String> {
    beside_log(".started")
        .map(|path| format!("--started={path}"))
        .into_iter()
        .chain(cancel_arg())
        .collect()
}

fn log_line(args: &[String]) -> io::Result<()> {
    if let Some(log) = var("FAKE_LOG") {
        let mut file = OpenOptions::new().create(true).append(true).open(log)?;
        writeln!(file, "{}", args.join(" "))?;
    }
    Ok(())
}

fn query() -> io::Result<ExitCode> {
    match var("FAKE_QUERY").as_deref() {
        Some("fail") => {
            write!(
                io::stderr(),
                "Loading: 1 package\nINFO: still loading\nERROR: no such target //src:gone\n"
            )?;
            Ok(ExitCode::from(7))
        }
        Some("checked") => {
            write!(io::stdout(), "{CHECKED_OWNER}")?;
            Ok(ExitCode::SUCCESS)
        }
        Some("owner") => {
            writeln!(
                io::stdout(),
                "{{\"type\":\"RULE\",\"rule\":{{\"name\":\"//src:bin\",\"ruleInput\":[\"//:src/main.rs\"]}}}}"
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Some("sleep") => {
            let mut args = started_args();
            args.push(HOLD.to_owned());
            probe(&args)?;
            Ok(ExitCode::SUCCESS)
        }
        _ => Ok(ExitCode::SUCCESS),
    }
}

fn builds_logged() -> usize {
    var("FAKE_LOG")
        .and_then(|log| fs::read_to_string(log).ok())
        .map_or(0, |text| {
            text.lines()
                .map(|line| format!(" {line} "))
                .filter(|line| [" build ", " test "].iter().any(|verb| line.contains(verb)))
                .count()
        })
}

fn findings() -> io::Result<()> {
    let gate_at = var("FAKE_GATE_AT").and_then(|text| text.parse::<usize>().ok());
    if gate_at.is_some_and(|at| builds_logged() >= at) {
        let mut args = started_args();
        args.push(HOLD.to_owned());
        args.extend(beside_log(".gate").map(|path| format!("--gate={path}")));
        probe(&args)?;
    }
    if let (Some(intended), Some(witness)) = (var("DX_GENERATE_INTENDED"), var("FAKE_WITNESS")) {
        fs::write(intended, witness)?;
    }
    Ok(())
}

fn deliver(beps: &Path, name: &str, target: Option<&str>) -> io::Result<()> {
    let Some(target) = target else {
        return Ok(());
    };
    let source = beps.join(format!("{name}.bep"));
    if source.is_file() {
        let _bytes = fs::copy(source, target)?;
        Ok(())
    } else {
        fs::write(target, "")
    }
}

fn build(beps: &Path, target: Option<&str>) -> io::Result<()> {
    let name = var("FAKE_BUILD").unwrap_or_default();
    match name.as_str() {
        "nobep" => Ok(()),
        "sleep" => {
            if let Some(path) = target {
                fs::write(path, "")?;
            }
            let mut args = started_args();
            args.push(HOLD.to_owned());
            probe(&args)
        }
        "findings" => {
            findings()?;
            deliver(beps, &name, target)
        }
        _ => deliver(beps, &name, target),
    }
}

fn run_probe(arguments: &str) -> io::Result<ExitCode> {
    if let Some(log) = var("FAKE_BAZEL_LOG") {
        let mut file = OpenOptions::new().create(true).append(true).open(log)?;
        writeln!(file, "start {}", process::id())?;
    }
    let program = var("FAKE_PROBE").ok_or_else(|| io::Error::other("FAKE_PROBE is not set"))?;
    let status = Command::new(program)
        .args(arguments.split_whitespace())
        .spawn()?
        .wait()?;
    Ok(status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
}

fn record(args: &[String]) -> io::Result<()> {
    if let Some(log) = var("DX_STUB_CALLS") {
        let mut file = OpenOptions::new().create(true).append(true).open(log)?;
        writeln!(file, "{}", args.join(" "))?;
    }
    if let Some(log) = var("DX_STUB_ARGV") {
        let mut file = fs::File::create(log)?;
        for arg in args {
            writeln!(file, "{arg}")?;
        }
    }
    Ok(())
}

pub(crate) fn bazel(args: &[String]) -> Option<io::Result<ExitCode>> {
    if var("DX_STUB_CALLS").is_some() || var("DX_STUB_ARGV").is_some() {
        let reply = var("DX_STUB_STDOUT").unwrap_or_default();
        return Some(
            record(args)
                .and_then(|()| write!(io::stdout(), "{reply}"))
                .map(|()| ExitCode::SUCCESS),
        );
    }
    let beps = var("FAKE_BEPS")?;
    Some(fake_bazel(Path::new(&beps), args))
}

fn fake_bazel(beps: &Path, args: &[String]) -> io::Result<ExitCode> {
    log_line(args)?;
    let padded = format!(" {} ", args.join(" "));
    let has = |verb: &str| padded.contains(&format!(" {verb} "));
    if has("query") || has("cquery") {
        return query();
    }
    if var("FAKE_VERBS").is_some_and(|verbs| !verbs.split(',').any(has)) {
        return Ok(ExitCode::SUCCESS);
    }
    if let Some(arguments) = var("FAKE_PROBE_ARGS") {
        return run_probe(&arguments);
    }
    let target = args.iter().find_map(|arg| arg.strip_prefix(BEP_FLAG));
    build(beps, target)?;
    let code = var("FAKE_EXIT").and_then(|text| text.parse::<u8>().ok());
    Ok(code.map_or(ExitCode::SUCCESS, ExitCode::from))
}
