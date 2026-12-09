//! Splits the text `helm template` prints into the chart files it came from.

use crate::kubernetes_preflight::check_file;
use core::fmt;

const SOURCE: &str = "# Source: ";

/// One chart file's share of the rendered text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedFile {
    /// The path relative to the chart root.
    pub path: String,
    /// The text.
    pub text: String,
}

/// The rendered text does not follow the `# Source:` grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Malformed(pub String);

impl fmt::Display for Malformed {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Joins a chart root and a path below it; an empty root leaves the path alone.
#[must_use]
#[inline]
pub fn join_rel(root: &str, rel: &str) -> String {
    if root.is_empty() {
        rel.to_owned()
    } else {
        format!("{root}/{rel}")
    }
}

/// The manifest documents of the rendered files, in the batches the schema check runs over.
///
/// Every file the chart owns, as `owns` says of its workspace path under `chart_root`, shares the first batch; each file the chart does not own is a batch of its own. A batch with no document is left out.
#[must_use]
#[inline]
pub fn document_batches(
    rendered: &[RenderedFile],
    chart_root: &str,
    owns: &dyn Fn(&str) -> bool,
) -> Vec<Vec<String>> {
    let mut owned: Vec<String> = Vec::new();
    let mut unowned: Vec<Vec<String>> = Vec::new();
    for file in rendered {
        let documents = check_file(&file.path, file.text.as_bytes())
            .documents
            .into_iter()
            .map(|document| document.text);
        if owns(&join_rel(chart_root, &file.path)) {
            owned.extend(documents);
        } else {
            unowned.push(documents.collect());
        }
    }
    core::iter::once(owned)
        .chain(unowned)
        .filter(|batch| !batch.is_empty())
        .collect()
}

/// Splits rendered text at its `# Source: <chart>/<path>` markers.
///
/// # Errors
///
/// Returns an error when the text is not UTF-8, has a bad marker, or has text before the first marker.
#[inline]
pub fn split_rendered(stdout: &[u8]) -> Result<Vec<RenderedFile>, Malformed> {
    let text = core::str::from_utf8(stdout).map_err(|err| Malformed(err.to_string()))?;
    let mut groups: Vec<RenderedFile> = Vec::new();
    for line in text.lines() {
        if let Some(source) = line.strip_prefix(SOURCE) {
            let path = source
                .trim()
                .split_once('/')
                .map(|(_, rel)| rel)
                .filter(|rel| !rel.is_empty())
                .ok_or_else(|| Malformed(format!("bad source marker {line:?}")))?;
            groups.push(RenderedFile {
                path: path.to_owned(),
                text: String::new(),
            });
        } else if line == "---" {
        } else if let Some(group) = groups.last_mut() {
            group.text.push_str(line);
            group.text.push('\n');
        } else if !line.trim().is_empty() {
            return Err(Malformed(
                "rendered text before the first source marker".to_owned(),
            ));
        }
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_rendered_strips_the_chart_name() {
        let out = b"---\n# Source: demo/templates/a.yaml\na: 1\n---\n# Source: demo/charts/sub/templates/b.yaml\nb: 2\n";
        let groups = split_rendered(out).expect("splits");
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].path, "templates/a.yaml");
        assert_eq!(groups[0].text, "a: 1\n");
        assert_eq!(groups[1].path, "charts/sub/templates/b.yaml");
        let _unused1 = split_rendered(b"stray: 1\n").unwrap_err();
        let _unused2 = split_rendered(b"# Source: demo\n").unwrap_err();
        let _unused3 = split_rendered(&[0xff, 0xfe]).unwrap_err();
        let actual = split_rendered(b"").expect("empty");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn documents_batch_by_whether_the_chart_owns_the_file() {
        let rendered = split_rendered(
            b"---\n# Source: c/templates/a.yaml\nkind: A\n---\n# Source: c/templates/b.yaml\nkind: B\n---\n# Source: c/charts/s/templates/x.yaml\nkind: X\n---\n# Source: c/templates/c.yaml\nkind: C\n",
        )
        .expect("splits");
        let owns = |path: &str| path.starts_with("charts/app/templates/");
        let batches = document_batches(&rendered, "charts/app", &owns);
        let kinds: Vec<Vec<&str>> = batches
            .iter()
            .map(|batch| batch.iter().map(|text| text.trim()).collect())
            .collect();
        assert_eq!(
            kinds,
            vec![vec!["kind: A", "kind: B", "kind: C"], vec!["kind: X"],]
        );
        let none = document_batches(&rendered, "charts/app", &|_| false);
        assert_eq!(none.len(), 4);
        assert_eq!(
            document_batches(&[], "", &|_| true),
            Vec::<Vec<String>>::new()
        );
    }
}
