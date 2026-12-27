use std::fs;

use dx_lockfiles::cabal;

fn module(name: &str, cabal_file: &str) -> Result<String, String> {
    let version = cabal::version(cabal_file).map_err(|error| error.to_string())?;
    let parts: Vec<String> = version.iter().map(u64::to_string).collect();
    Ok(format!(
        "module {name} (version) where\n\nimport Data.Version (Version, makeVersion)\n\nversion :: Version\nversion = makeVersion [{}]\n",
        parts.join(", ")
    ))
}

fn run(args: &[String]) -> Result<(), String> {
    let [cabal_file, name, out] = args else {
        return Err("usage: haskell_cabal_paths <cabal file> <module> <out>".to_owned());
    };
    let text = fs::read_to_string(cabal_file).map_err(|error| format!("{cabal_file}: {error}"))?;
    let source = module(name, &text).map_err(|error| format!("{cabal_file}: {error}"))?;
    fs::write(out, source).map_err(|error| format!("{out}: {error}"))
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}
