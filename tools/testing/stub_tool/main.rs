mod deploy;
mod exec;
mod probe;

use std::env;
use std::fs;
use std::io::{self, BufRead as _, Write as _};
use std::path::Path;
use std::process::ExitCode;

fn mode() -> Option<String> {
    let me = env::current_exe().ok()?;
    if me.with_extension("exit").is_file() {
        return Some("sidecar".to_owned());
    }
    Some(me.file_stem()?.to_string_lossy().into_owned())
}

fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn status(code: u8) -> Result<ExitCode, io::Error> {
    Ok(ExitCode::from(code))
}

const HELM_TEMPLATE: &str = "---\n# Source: renamed/templates/deploy.yaml\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: \"2\"\n---\n# Source: renamed/charts/sub/templates/x.yaml\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: other\n";

const TERRAFORM_INVALID: &str = "{\"format_version\":\"1.0\",\"valid\":false,\"error_count\":1,\"warning_count\":0,\"diagnostics\":[{\"severity\":\"error\",\"summary\":\"Unsupported argument\",\"detail\":\"bad\",\"range\":{\"filename\":\"main.tf\",\"start\":{\"line\":2,\"column\":3},\"end\":{\"line\":2,\"column\":8}}}]}";

fn kubeconform_invalid(args: &[String]) -> Result<ExitCode, io::Error> {
    let documents: Vec<String> = args
        .iter()
        .filter(|arg| arg.contains("dx-kubeconform"))
        .map(|arg| {
            format!(
                "{{\"filename\":\"{}\",\"kind\":\"Deployment\",\"name\":\"web\",\"version\":\"apps/v1\",\"status\":\"statusInvalid\",\"msg\":\"jsonschema: does not validate\",\"validationErrors\":[{{\"path\":\"/spec/replicas\",\"msg\":\"expected integer, but got string\"}}]}}",
                quoted(arg)
            )
        })
        .collect();
    write!(io::stdout(), "{{\"resources\":[{}]}}", documents.join(","))?;
    status(1)
}

fn opa(args: &[String]) -> Result<ExitCode, io::Error> {
    let last = args.last().map_or("", String::as_str);
    write!(
        io::stderr(),
        "{{\"errors\":[{{\"message\":\"undefined function data.lib.nope\",\"code\":\"rego_type_error\",\"location\":{{\"file\":\"{}\",\"row\":3,\"col\":6}}}}]}}",
        quoted(last)
    )?;
    status(1)
}

fn graphql_eslint(args: &[String]) -> Result<ExitCode, io::Error> {
    if args.first().is_none_or(|arg| arg != "--typecheck") {
        return status(3);
    }
    let last = args.last().map_or("", String::as_str);
    write!(
        io::stdout(),
        "[{{\"filePath\":\"{}\",\"messages\":[{{\"ruleId\":\"@graphql-eslint/fields-on-correct-type\",\"severity\":2,\"message\":\"Cannot query field\",\"line\":1,\"column\":9}}]}}]",
        quoted(last)
    )?;
    status(1)
}

fn terraform(args: &[String]) -> Result<ExitCode, io::Error> {
    let joined = args.join(" ");
    if joined.contains("init") {
        return status(0);
    }
    if joined.contains("validate") {
        write!(io::stdout(), "{TERRAFORM_INVALID}")?;
        return status(1);
    }
    status(9)
}

fn marker_beside_binary() -> Result<ExitCode, io::Error> {
    let me = env::current_exe()?;
    let dir = me.parent().unwrap_or(&me);
    fs::write(dir.join("ambient-uv-ran"), "")?;
    status(0)
}

fn reject_ref(args: &[String]) -> Result<ExitCode, io::Error> {
    let (Some(target), Some(message)) = (args.first(), args.get(1)) else {
        return status(98);
    };
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.split_whitespace().nth(2) == Some(target.as_str()) {
            writeln!(io::stderr(), "{message}")?;
            return status(1);
        }
    }
    status(0)
}

fn sidecar(args: &[String]) -> Result<ExitCode, io::Error> {
    let me = env::current_exe()?;
    let beside = |extension: &str| me.with_extension(extension);
    let subcommand = args.first().map_or("", String::as_str);
    let calls = beside("calls");
    let earlier = fs::read_to_string(&calls)
        .unwrap_or_default()
        .lines()
        .filter(|line| *line == subcommand)
        .count();
    append(&calls, &format!("{subcommand}\n"))?;
    let mut lines = String::new();
    for arg in args {
        lines.push_str(arg);
        lines.push('\n');
    }
    append(&beside("args"), &lines)?;
    let reply = |extension: &str| {
        [
            format!("{subcommand}.{earlier}.{extension}"),
            format!("{subcommand}.{extension}"),
            extension.to_owned(),
        ]
        .iter()
        .find_map(|name| fs::read(beside(name)).ok())
        .unwrap_or_default()
    };
    io::stdout().write_all(&reply("stdout"))?;
    io::stderr().write_all(&reply("stderr"))?;
    let code = String::from_utf8_lossy(&reply("exit")).trim().parse().ok();
    status(code.unwrap_or(0))
}

fn append(path: &Path, text: &str) -> Result<(), io::Error> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(text.as_bytes())
}

fn run(args: &[String]) -> Result<ExitCode, io::Error> {
    let name = mode().unwrap_or_default();
    match name.as_str() {
        "argc" => Ok(ExitCode::from(
            u8::try_from(args.len().saturating_add(4)).unwrap_or(u8::MAX),
        )),
        "env-set" => {
            let set = args.first().is_some_and(|var| env::var_os(var).is_some());
            Ok(ExitCode::from(if set { 90 } else { 0 }))
        }
        "verb-order" => Ok(ExitCode::from(if args == ["fix", "-c", "x"] {
            7
        } else {
            1
        })),
        "echo-args" => {
            let mut out = io::stdout().lock();
            for arg in args {
                writeln!(out, "{arg}")?;
            }
            Ok(ExitCode::SUCCESS)
        }
        "cat" => {
            for arg in args {
                io::stdout().write_all(&fs::read(arg)?)?;
            }
            status(0)
        }
        "lint-fails" => Ok(ExitCode::from(
            if args.first().is_some_and(|a| a == "lint") {
                3
            } else {
                9
            },
        )),
        "helm" => {
            if args.first().is_some_and(|a| a == "template") {
                write!(io::stdout(), "{HELM_TEMPLATE}")?;
            }
            Ok(ExitCode::SUCCESS)
        }
        "kubeconform-invalid" => kubeconform_invalid(args),
        "kubeconform-clean" => {
            write!(io::stdout(), "{{\"resources\":[]}}")?;
            Ok(ExitCode::SUCCESS)
        }
        "opa" => opa(args),
        "reject-ref" => reject_ref(args),
        "graphql-eslint" => graphql_eslint(args),
        "terraform" => terraform(args),
        "dialyzer" => {
            writeln!(
                io::stdout(),
                "src/a.erl:3:5: Function f/0 has no local return"
            )?;
            status(2)
        }
        "uv" => marker_beside_binary(),
        "bazel" => {
            if let Some(result) = exec::bazel(args) {
                return result;
            }
            writeln!(io::stderr(), "ERROR: no such repository '@dx_tools'")?;
            status(2)
        }
        "version-line" => {
            writeln!(io::stdout(), "tool 1.2.3")?;
            Ok(ExitCode::SUCCESS)
        }
        "post-receive" => {
            drop(fs::rename("refs/heads/next", "refs/heads/main"));
            status(0)
        }
        "sidecar" => sidecar(args),
        "succeed" => Ok(ExitCode::SUCCESS),
        "no-such-remote" => {
            writeln!(io::stdout(), "https://github.com/owner/repo.git")?;
            writeln!(io::stderr(), "error: No such remote 'origin'")?;
            Ok(ExitCode::from(2))
        }
        other => {
            if let Some(result) = deploy::run(other, args) {
                return result;
            }
            if let Some(result) = probe::run(other) {
                return result;
            }
            writeln!(io::stderr(), "stub_tool: unknown mode {other}")?;
            Ok(ExitCode::from(99))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    run(&args).unwrap_or(ExitCode::FAILURE)
}
