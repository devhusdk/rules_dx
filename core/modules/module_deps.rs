use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

use dx_module_bazel::{ModuleFile, Value};

fn module_deps_rs(text: &str) -> Result<String, String> {
    let module = ModuleFile::parse(text).map_err(|error| error.to_string())?;
    let mut rows = String::new();
    for call in module.calls_named("bazel_dep") {
        if call.arg("dev_dependency").and_then(Value::as_ident) == Some("True") {
            continue;
        }
        let literal = |key| {
            call.str(key)
                .ok_or_else(|| format!("MODULE.bazel:{}: bazel_dep has no {key}", call.line))
        };
        rows = format!(
            "{rows}    ({:?}, {:?}),\n",
            literal("name")?,
            literal("version")?
        );
    }
    Ok(format!(
        "pub const RULES_DX_DEPS: &[(&str, &str)] = &[\n{rows}];\n"
    ))
}

fn run(args: &[String]) -> Result<(), String> {
    let [module_file, out] = args else {
        return Err("usage: module_deps <MODULE.bazel> <out>".to_owned());
    };
    let text =
        fs::read_to_string(module_file).map_err(|error| format!("{module_file}: {error}"))?;
    fs::write(out, module_deps_rs(&text)?).map_err(|error| format!("{out}: {error}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr(), "module_deps: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::module_deps_rs;

    #[test]
    fn dev_dependencies_are_left_out() {
        let text = "bazel_dep(name = \"rules_cc\", version = \"0.2\")\nbazel_dep(name = \"stardoc\", version = \"0.8\", dev_dependency = True)\nbazel_dep(name = \"zlib\", version = \"1.4\", repo_name = \"z\")\n";
        assert_eq!(
            module_deps_rs(text),
            Ok("pub const RULES_DX_DEPS: &[(&str, &str)] = &[\n    (\"rules_cc\", \"0.2\"),\n    (\"zlib\", \"1.4\"),\n];\n".to_owned())
        );
    }

    #[test]
    fn a_dependency_without_a_version_is_refused() {
        assert_eq!(
            module_deps_rs("\nbazel_dep(name = \"rules_cc\")\n"),
            Err("MODULE.bazel:2: bazel_dep has no version".to_owned())
        );
    }
}
