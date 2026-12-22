use std::fs;

#[inline]
pub fn expand_arguments(args: &[String]) -> Result<Vec<String>, String> {
    let mut expanded = Vec::with_capacity(args.len());
    for arg in args {
        match arg.strip_prefix('@') {
            Some(path) => {
                let text = fs::read_to_string(path)
                    .map_err(|error| format!("cannot read {path}: {error}"))?;
                expanded.extend(text.lines().map(str::to_owned));
            }
            None => expanded.push(arg.clone()),
        }
    }
    Ok(expanded)
}
