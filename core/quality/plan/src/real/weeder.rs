pub(super) const HIE_REL: &str = "weeder.hie";
pub(super) const CONFIG_FILE: &str = "weeder.toml";

pub(super) fn config(args: &[String], staged: &[&str]) -> Result<String, String> {
    let modules = match args.split_first() {
        Some((kind, hidden)) if kind == "library" => exposed(hidden, staged),
        Some((kind, [main])) if kind == "main" => vec![main_module(main).to_owned()],
        _ => {
            return Err(format!(
                "weeder needs the roots of the target, got {args:?}"
            ));
        }
    };
    let patterns: Vec<String> = modules
        .iter()
        .map(|module| format!("\"^{}$\"", module.replace('.', "\\\\.")))
        .collect();
    Ok(format!(
        "roots = []\nroot-modules = [{}]\ntype-class-roots = true\nunused-types = false\n",
        patterns.join(", ")
    ))
}

fn exposed(hidden: &[String], staged: &[&str]) -> Vec<String> {
    staged
        .iter()
        .filter_map(|name| {
            let (_, module) = name
                .strip_prefix(HIE_REL)?
                .strip_prefix('/')?
                .split_once('/')?;
            Some(module.strip_suffix(".hie")?.replace('/', "."))
        })
        .filter(|module| !hidden.contains(module))
        .collect()
}

fn main_module(main: &str) -> &str {
    let (module, last) = main.rsplit_once('.').unwrap_or(("Main", main));
    if last.starts_with(char::is_uppercase) {
        main
    } else {
        module
    }
}
