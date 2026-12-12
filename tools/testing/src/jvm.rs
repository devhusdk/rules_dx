use crate::env_inputs::env_file;
use crate::files::path_text;
use crate::process::{Run, run};
use std::env;
use std::path::PathBuf;

#[must_use]
#[track_caller]
#[inline]
pub fn classpath(vars: &[&str]) -> String {
    let joined = env::join_paths(vars.iter().map(|var| env_file(var)))
        .unwrap_or_else(|err| panic!("classpath entries join: {err}"));
    joined.to_string_lossy().into_owned()
}

#[must_use]
#[track_caller]
#[inline]
pub fn compile_jvm(
    compiler_var: &str,
    label: &str,
    flags: &[&str],
    sources: &[PathBuf],
    classpath_vars: &[&str],
) -> Run {
    let classes = dx_test_scratch::tempdir(&format!("classes-{label}"));
    let out = path_text(classes.path());
    let path = classpath(classpath_vars);
    let names: Vec<String> = sources
        .iter()
        .map(|source| source.to_string_lossy().into_owned())
        .collect();
    let mut args: Vec<&str> = flags.to_vec();
    args.extend(["-d", out.as_str()]);
    if !classpath_vars.is_empty() {
        args.extend(["-classpath", path.as_str()]);
    }
    args.extend(names.iter().map(String::as_str));
    run(&env_file(compiler_var), &args, &[])
        .unwrap_or_else(|err| panic!("{compiler_var} runs: {err}"))
}
