use std::fs;
use std::path::{Component, Path, PathBuf};

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let (out_arg, steps) = args.split_first().ok_or("missing output directory")?;
    let out = PathBuf::from(out_arg);
    fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    let mut rest = steps.iter();
    while let Some(step) = rest.next() {
        match step.as_str() {
            "--dir" => {
                let rel_arg = rest.next().ok_or("--dir needs a path")?;
                let dest = below(&out, rel_arg)?;
                fs::create_dir_all(&dest)
                    .map_err(|error| format!("{}: {error}", dest.display()))?;
            }
            "--copy" => {
                let source = rest.next().ok_or("--copy needs a source")?;
                let rel_arg = rest.next().ok_or("--copy needs a path")?;
                dx_os_sys_core::tree::copy(Path::new(source), &below(&out, rel_arg)?)
                    .map_err(|error| error.to_string())?;
            }
            other => return Err(format!("unknown step {other}")),
        }
    }
    Ok(())
}

fn below(out: &Path, rel_text: &str) -> Result<PathBuf, String> {
    let rel = Path::new(rel_text);
    if !rel
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("{} leaves the output directory", rel.display()));
    }
    Ok(out.join(rel))
}
