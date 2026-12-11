use super::update_unused::Unused;
use alloc::collections::BTreeMap;
use core::cmp::Reverse;
use dx_error::DxError;
use std::fs;
use std::path::Path;

pub(super) fn prune(workspace: &Path, unused: &[Unused]) -> Result<Vec<Unused>, DxError> {
    let mut by_manifest: BTreeMap<&str, Vec<&Unused>> = BTreeMap::new();
    for item in unused {
        by_manifest.entry(&item.manifest).or_default().push(item);
    }
    let mut removed = Vec::new();
    for (manifest, mut items) in by_manifest {
        let path = workspace.join(manifest);
        let text = fs::read_to_string(&path)
            .map_err(|err| DxError::from_io(format!("{manifest}: {err}"), &err))?;
        let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
        items.sort_by_key(|item| Reverse(item.line));
        let json = Path::new(manifest)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
        let mut changed = false;
        for item in items {
            if !item
                .line
                .checked_sub(1)
                .and_then(|at| lines.get(at))
                .is_some_and(|line| removable(line, &item.name))
            {
                continue;
            }
            let last = lines.remove(item.line - 1);
            if json && !last.trim_end().ends_with(',') {
                drop_trailing_comma(&mut lines, item.line - 1);
            }
            removed.push(Unused {
                set: item.set.clone(),
                name: item.name.clone(),
                manifest: item.manifest.clone(),
                line: item.line,
            });
            changed = true;
        }
        if changed {
            dx_atomic_fs::write_atomic(&path, lines.concat().as_bytes())
                .map_err(|err| DxError::from_io(format!("{manifest}: {err}"), &err))?;
        }
    }
    removed.sort_by(|first, second| (&first.set, &first.name).cmp(&(&second.set, &second.name)));
    Ok(removed)
}

fn removable(line: &str, name: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.starts_with("[\"") {
        return false;
    }
    if trimmed.ends_with(['{', '[', '(']) {
        return false;
    }
    let lower = trimmed.to_lowercase();
    let name_next = name.to_lowercase();
    lower.contains(&name_next) || lower.contains(&name_next.replace('-', "_"))
}

fn drop_trailing_comma(lines: &mut [String], before: usize) {
    let Some(prev) = lines
        .iter_mut()
        .take(before)
        .rev()
        .find(|line_value| !line_value.trim().is_empty())
    else {
        return;
    };
    let body = prev.trim_end();
    if let Some(stripped) = body.strip_suffix(',')
        && let Some((_, ending)) = prev.split_at_checked(body.len())
    {
        *prev = format!("{stripped}{ending}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, manifest: &str, line: usize) -> Unused {
        Unused {
            set: "s".to_owned(),
            name: name.to_owned(),
            manifest: manifest.to_owned(),
            line,
        }
    }

    #[test]
    fn removes_a_crate_and_the_last_npm_entry() {
        let dir = dx_test_scratch::scratch("dx-exec-update-").unwrap();
        let root = dir.path();
        let cargo = dx_ecosystems::Ecosystem::Cargo.manifest_name();
        let npm = dx_ecosystems::Ecosystem::Npm.manifest_name();
        fs::write(
            root.join(cargo),
            "[dependencies]\nserde = \"1\"\nregex = \"1\"\n\n[dependencies.big]\nversion = \"1\"\n",
        )
        .unwrap();
        fs::write(
            root.join(npm),
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\",\n    \"left-pad\": \"1.0.0\"\n  }\n}\n",
        )
        .unwrap();
        let found = [
            item("regex", cargo, 3),
            item("big", cargo, 5),
            item("left-pad", npm, 4),
        ];
        let removed = prune(root, &found).unwrap();
        assert_eq!(removed.len(), 2);
        assert_eq!(
            fs::read_to_string(root.join(cargo)).unwrap(),
            "[dependencies]\nserde = \"1\"\n\n[dependencies.big]\nversion = \"1\"\n"
        );
        assert_eq!(
            fs::read_to_string(root.join(npm)).unwrap(),
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n"
        );
    }
}
