#[must_use]
#[inline]
pub fn exported_functions(module: &str) -> Vec<&str> {
    module
        .lines()
        .filter_map(|line| line.strip_prefix("export function "))
        .filter_map(|rest| rest.split_once('(').map(|pair| pair.0))
        .collect()
}

#[must_use]
#[inline]
pub fn import_specifiers(module: &str) -> Vec<&str> {
    module
        .lines()
        .filter(|line| line.starts_with("import ") || line.starts_with("export "))
        .filter_map(|line| line.rsplit_once(" from ").map(|pair| pair.1))
        .map(|tail| tail.trim().trim_end_matches(';'))
        .filter_map(|quoted| {
            quoted
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
                .or_else(|| {
                    let rest = quoted.strip_prefix('\'')?;
                    rest.strip_suffix('\'')
                })
        })
        .collect()
}
