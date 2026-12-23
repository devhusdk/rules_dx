use std::path::Path;

pub const DISJUNCTION: &str = "empty disjunction";
pub const VALUE_ERRORS: [&str; 2] = [DISJUNCTION, "structural cycle"];
pub const MODULE_ERRORS: [&str; 4] = [
    "invalid module file ",
    "language version ",
    "module replace for ",
    "no language version declared in module.cue",
];

#[inline]
#[must_use]
pub fn cue_module_roots<'a>(rels: impl Iterator<Item = &'a str>) -> Vec<String> {
    rels.filter_map(|rel| {
        if rel == "cue.mod/module.cue" {
            Some(String::new())
        } else {
            rel.strip_suffix("/cue.mod/module.cue").map(str::to_owned)
        }
    })
    .collect()
}

#[inline]
#[must_use]
pub fn cue_module_root(modules: &[String], rel: &str) -> String {
    let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    modules
        .iter()
        .filter(|root| root.is_empty() || Path::new(dir).starts_with(root))
        .max_by_key(|root| root.len())
        .map_or_else(|| dir.to_owned(), Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::{cue_module_root, cue_module_roots};

    #[test]
    fn a_file_belongs_to_the_nearest_module_above_it() {
        let modules = |rels: &[&str]| cue_module_roots(rels.iter().copied());
        let nested = modules(&["a/cue.mod/module.cue", "a/b/cue.mod/module.cue", "a/x.cue"]);
        let rooted = modules(&["cue.mod/module.cue", "a/cue.mod/module.cue"]);
        for (known, rel, root) in [
            (&nested, "a/x.cue", "a"),
            (&nested, "a/b/c/x.cue", "a/b"),
            (&nested, "a/bc/x.cue", "a"),
            (&nested, "ab/x.cue", "ab"),
            (&nested, "x.cue", ""),
            (&rooted, "a/x.cue", "a"),
            (&rooted, "b/x.cue", ""),
        ] {
            assert_eq!(cue_module_root(known, rel), root, "{known:?} {rel}");
        }
    }
}
