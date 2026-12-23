#![deny(clippy::indexing_slicing, clippy::string_slice)]

use openapiv3::OpenAPI;
use progenitor::{GenerationSettings, Generator, InterfaceStyle};
use serde_json as _;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn generate(spec: &str) -> Result<String, String> {
    let api: OpenAPI =
        serde_yaml::from_str(spec).map_err(|error| format!("parse spec: {error}"))?;
    let mut generator =
        Generator::new(GenerationSettings::default().with_interface(InterfaceStyle::Positional));
    let tokens = generator
        .generate_tokens(&api)
        .map_err(|error| format!("generate: {error}"))?;
    let file =
        syn::parse2(tokens).map_err(|error| format!("generated code does not parse: {error}"))?;
    Ok(prettyplease::unparse(&file))
}

fn run(args: &[String]) -> Result<(), String> {
    let (Some(spec), Some(out), None) = (args.first(), args.get(1), args.get(2)) else {
        return Err("usage: dx_progenitor SPEC OUT".to_owned());
    };
    let text = fs::read_to_string(spec).map_err(|error| format!("read {spec}: {error}"))?;
    let code = generate(&text)?;
    fs::write(out, code).map_err(|error| format!("write {out}: {error}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            writeln!(io::stderr(), "dx_progenitor: {message}").unwrap_or_default();
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = r#"
openapi: 3.0.0
info: {title: pets, version: "1"}
paths:
  /pets/{pet_id}:
    get:
      operationId: get_pet
      parameters:
        - {name: pet_id, in: path, required: true, schema: {type: integer, format: int64}}
      responses:
        "204": {description: found}
"#;

    #[test]
    fn rejects_non_openapi_input() {
        let error = generate("not: an api").unwrap_err();
        assert!(error.starts_with("parse spec:"), "{error}");
    }

    #[test]
    fn each_operation_becomes_a_client_method() {
        let code = generate(SPEC).unwrap();
        for wanted in ["pub struct Client", "pub async fn get_pet<", "pet_id: i64"] {
            assert!(code.contains(wanted), "{wanted} is missing from:\n{code}");
        }
    }

    #[test]
    fn a_failed_run_says_which_file_it_could_not_use() {
        let usage = "usage: dx_progenitor SPEC OUT";
        let missing = "/nonexistent/dx/api.yaml";
        for (args, wanted) in [
            (&[][..], usage),
            (&["a", "b", "c"], usage),
            (&[missing, "out.rs"], "read /nonexistent/dx/api.yaml: "),
        ] {
            let args: Vec<String> = args.iter().map(ToString::to_string).collect();
            let error = run(&args).unwrap_err();
            assert!(error.starts_with(wanted), "{args:?}: {error}");
        }
    }
}
