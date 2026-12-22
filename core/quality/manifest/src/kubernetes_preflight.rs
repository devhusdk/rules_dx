use std::collections::BTreeMap;

use crate::problem;
pub use crate::problem::Problem;
pub use crate::yaml_index::escape;
use crate::yaml_index::{Offsets, Raw, SyntaxAt, scan_yaml as scan};

pub const RULE_SYNTAX: &str = "dx/kubernetes-syntax";
pub const RULE_NOT_MANIFEST: &str = "dx/kubernetes-not-manifest";

pub const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

const CAPTURED: &[&str] = &["/apiVersion", "/kind", "/metadata/name"];

const BOM: char = '\u{feff}';

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    pub api_version: Option<String>,
    pub column: u64,
    pub end: usize,
    pub kind: Option<String>,
    pub line: u64,
    pub name: Option<String>,
    pub pointers: BTreeMap<String, (u64, u64)>,
    pub start: usize,
    pub text: String,
}

impl Document {
    #[must_use]
    pub fn locate(&self, pointer: &str) -> (u64, u64) {
        let mut at = pointer;
        loop {
            if let Some(found) = self.pointers.get(at) {
                return *found;
            }
            match at.rsplit_once('/') {
                Some((parent, _)) => at = parent,
                None => return (self.line, self.column),
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preflight {
    pub documents: Vec<Document>,
    pub problems: Vec<Problem>,
}

fn syntax(line: usize, col: usize, detail: &str) -> Problem {
    problem::syntax(RULE_SYNTAX, line, col, detail)
}

fn syntax_at(err: &SyntaxAt) -> Problem {
    syntax(err.line, err.col, &err.detail)
}

fn scan_yaml(text: &str) -> Result<Vec<Raw>, Problem> {
    scan(text, CAPTURED).map_err(|err| syntax_at(&err))
}

fn decode(bytes: &[u8]) -> Result<(&str, usize), Problem> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(syntax(
            0,
            0,
            &format!("the file is larger than {MAX_MANIFEST_BYTES} bytes"),
        ));
    }
    let text = core::str::from_utf8(bytes)
        .map_err(|error| syntax(0, 0, &format!("the file is not UTF-8: {error}")))?;
    Ok(match text.strip_prefix(BOM) {
        Some(rest) => (rest, BOM.len_utf8()),
        None => (text, 0),
    })
}

fn finish(raw: Raw, start: usize, end: usize, text: &str, bom: usize) -> Option<Document> {
    let (line, column) = raw.root.unwrap_or_default();
    let mut slice = text.get(start..end)?;
    if raw.explicit {
        slice = slice.strip_prefix("---").unwrap_or(slice);
    }
    let mut pointers = raw.pointers;
    let _unused = pointers.entry(String::new()).or_insert((line, column));
    let take = |captured: &BTreeMap<String, String>, key: &str| captured.get(key).cloned();
    Some(Document {
        api_version: take(&raw.captured, "/apiVersion"),
        column,
        end: end + bom,
        kind: take(&raw.captured, "/kind"),
        line,
        name: take(&raw.captured, "/metadata/name"),
        pointers,
        start: start + bom,
        text: slice.to_owned(),
    })
}

fn yaml_documents(text: &str, bom: usize) -> Result<Vec<(Document, bool)>, Problem> {
    let raws = scan_yaml(text)?;
    let offsets = Offsets::new(text);
    let starts: Vec<usize> = raws
        .iter()
        .map(|raw| offsets.byte(raw.start_char))
        .collect();
    let ends = starts
        .iter()
        .skip(1)
        .copied()
        .chain(core::iter::once(text.len()));
    raws.into_iter()
        .zip(starts.iter().copied().zip(ends))
        .map(|(raw, (start, end))| {
            let empty = raw.empty;
            finish(raw, start, end.max(start), text, bom).map(|document| (document, empty))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| syntax(0, 0, "the document offsets are out of range"))
}

fn json_document(text: &str, bom: usize) -> Result<Option<Document>, Problem> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|err| syntax(err.line(), err.column().saturating_sub(1), &err.to_string()))?;
    let field = |pointer: &str| {
        value
            .pointer(pointer)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    let mut document = match scan_yaml(text) {
        Ok(mut raws) if raws.len() == 1 => finish(raws.remove(0), 0, text.len(), text, bom)
            .ok_or_else(|| syntax(0, 0, "the document offsets are out of range"))?,
        _ => Document {
            end: text.len() + bom,
            start: bom,
            ..Document::default()
        },
    };
    text.clone_into(&mut document.text);
    document.api_version = field("/apiVersion");
    document.kind = field("/kind");
    document.name = field("/metadata/name");
    Ok((!value.is_null()).then_some(document))
}

#[must_use]
pub fn check_file(path: &str, bytes: &[u8]) -> Preflight {
    let mut out = Preflight::default();
    let (text, bom) = match decode(bytes) {
        Ok(decoded) => decoded,
        Err(problem) => {
            out.problems.push(problem);
            return out;
        }
    };
    let documents = if std::path::Path::new(path)
        .extension()
        .is_some_and(|ext| ext == "json")
    {
        json_document(text, bom)
            .map(|document| document.map(|doc| (doc, false)).into_iter().collect())
    } else {
        yaml_documents(text, bom)
    };
    let documents = match documents {
        Ok(documents) => documents,
        Err(problem) => {
            out.problems.push(problem);
            return out;
        }
    };
    for (document, empty) in documents {
        if empty {
            continue;
        }
        if document.api_version.is_none() && document.kind.is_none() {
            out.problems.push(Problem {
                column: document.column,
                line: document.line,
                message: "not a Kubernetes manifest: the document has neither apiVersion nor kind"
                    .to_owned(),
                rule: RULE_NOT_MANIFEST,
            });
            continue;
        }
        out.documents.push(document);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "# lead\napiVersion: v1\nkind: Pod\nmetadata:\n  name: a\nspec:\n  containers:\n    - name: c\n      image: x\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: \"b/c~d\"\n";

    #[test]
    fn splits_documents_with_identity_and_ranges() {
        let checked = check_file("m.yaml", TWO.as_bytes());
        assert!(checked.problems.is_empty(), "{:?}", checked.problems);
        let [ref first, ref second] = *checked.documents.as_slice() else {
            panic!("two documents: {:?}", checked.documents);
        };
        assert_eq!(first.kind.as_deref(), Some("Pod"));
        assert_eq!(first.api_version.as_deref(), Some("v1"));
        assert_eq!(first.name.as_deref(), Some("a"));
        assert_eq!((first.line, first.column), (2, 1));
        assert_eq!(second.kind.as_deref(), Some("Deployment"));
        assert_eq!(second.name.as_deref(), Some("b/c~d"));
        assert_eq!(second.line, 11);
        assert!(first.text.contains("kind: Pod"));
        assert!(!first.text.contains("Deployment"));
        assert!(!second.text.contains("---"));
        assert!(second.text.contains("kind: Deployment"));
        assert_eq!(TWO.get(second.start..second.start + 3), Some("---"));
        assert_eq!(second.end, TWO.len());
    }

    #[test]
    fn maps_pointers_to_keys_and_items() {
        let checked = check_file("m.yaml", TWO.as_bytes());
        let first = &checked.documents[0];
        assert_eq!(first.pointers.get("/spec"), Some(&(6, 1)));
        assert_eq!(first.pointers.get("/spec/containers"), Some(&(7, 3)));
        assert_eq!(first.pointers.get("/spec/containers/0"), Some(&(8, 7)));
        assert_eq!(
            first.pointers.get("/spec/containers/0/image"),
            Some(&(9, 7))
        );
        assert_eq!(first.locate("/spec/containers/0/missing/deeper"), (8, 7));
        assert_eq!(first.locate(""), (2, 1));
        assert_eq!(first.locate("/nowhere"), (2, 1));
    }

    #[test]
    fn escapes_pointer_tokens() {
        let checked = check_file(
            "m.yaml",
            b"apiVersion: v1\nkind: ConfigMap\ndata:\n  a/b~c: x\n",
        );
        let document = &checked.documents[0];
        assert_eq!(document.pointers.get("/data/a~1b~0c"), Some(&(4, 3)));
    }

    #[test]
    fn positions_after_multibyte_text_stay_right() {
        let text =
            "# \u{e9}\napiVersion: v1\nkind: Pod\n---\n# \u{fc}\napiVersion: v1\nkind: Service\n";
        let checked = check_file("m.yaml", text.as_bytes());
        let second = &checked.documents[1];
        assert_eq!(text.get(second.start..second.start + 3), Some("---"));
        assert_eq!(second.line, 6);
        assert!(second.text.contains("kind: Service"));
    }

    #[test]
    fn empty_documents_are_skipped() {
        let checked = check_file("m.yaml", b"---\n---\napiVersion: v1\nkind: Pod\n---\n");
        assert!(checked.problems.is_empty(), "{:?}", checked.problems);
        assert_eq!(checked.documents.len(), 1);
        let actual = check_file("m.yaml", b"").documents;
        assert!(actual.is_empty(), "{actual:?}");
        let commented = check_file("m.yaml", b"# only\n").documents;
        assert!(commented.is_empty(), "{commented:?}");
    }

    #[test]
    fn documents_without_identity_are_not_manifests() {
        let checked = check_file("m.yaml", b"apiVersion: v1\nkind: Pod\n---\nfoo: bar\n");
        assert_eq!(checked.documents.len(), 1);
        assert_eq!(checked.problems.len(), 1);
        assert_eq!(checked.problems[0].rule, RULE_NOT_MANIFEST);
        assert_eq!(checked.problems[0].line, 4);
        let only_kind = check_file("m.yaml", b"kind: Pod\n");
        assert!(only_kind.problems.is_empty(), "{:?}", only_kind.problems);
        assert_eq!(only_kind.documents.len(), 1);
        let list = check_file("m.yaml", b"- a\n");
        assert_eq!(list.problems[0].rule, RULE_NOT_MANIFEST);
    }

    #[test]
    fn json_stays_one_document() {
        let text =
            "{\n  \"apiVersion\": \"v1\",\n  \"kind\": \"Pod\",\n  \"spec\": {\"x\": 1}\n}\n";
        let checked = check_file("p.json", text.as_bytes());
        assert!(checked.problems.is_empty(), "{:?}", checked.problems);
        let [ref document] = *checked.documents.as_slice() else {
            panic!("one document");
        };
        assert_eq!(document.kind.as_deref(), Some("Pod"));
        assert_eq!(document.text, text);
        assert_eq!(document.locate("/spec/x").0, 4);
        let tabs = "{\n\t\"apiVersion\": \"v1\",\n\t\"kind\": \"Pod\"\n}\n";
        let tabs_checked = check_file("p.json", tabs.as_bytes());
        assert_eq!(tabs_checked.documents[0].kind.as_deref(), Some("Pod"));
        let json_only = "{\"apiVersion\": \"v1\", \"kind\": \"Pod\", \"immutable\":\ttrue}";
        let unindexed = check_file("p.json", json_only.as_bytes());
        assert_eq!(unindexed.documents[0].kind.as_deref(), Some("Pod"));
        assert_eq!(unindexed.documents[0].locate("/immutable"), (0, 0));
        let plain = check_file("p.json", br#"{"name":"x"}"#);
        assert_eq!(plain.problems[0].rule, RULE_NOT_MANIFEST);
    }

    #[test]
    fn syntax_errors_are_located() {
        let checked = check_file("m.yaml", b"apiVersion: v1\nkind: [\n");
        assert_eq!(checked.problems[0].rule, RULE_SYNTAX);
        assert!(checked.documents.is_empty(), "{:?}", checked.documents);
        let json = check_file("p.json", b"{\n  \"a\": }");
        assert_eq!(json.problems[0].rule, RULE_SYNTAX);
        assert_eq!(json.problems[0].line, 2);
        assert!(
            json.problems[0].shown_in("p.json").starts_with("p.json:2:"),
            "{json:?}"
        );
        let flow = check_file("m.yaml", b"? [a]\n: b\n");
        assert_eq!(flow.problems[0].rule, RULE_SYNTAX);
    }

    #[test]
    fn invalid_utf8_and_oversize_fail() {
        for bytes in [vec![0xff, 0xfe, 0x00], vec![b'a'; MAX_MANIFEST_BYTES + 1]] {
            let checked = check_file("m.yaml", &bytes);
            assert_eq!(checked.problems[0].rule, RULE_SYNTAX);
            assert_eq!(checked.problems[0].shown_in("m.yaml"), "m.yaml");
        }
    }

    #[test]
    fn a_bom_shifts_byte_ranges_only() {
        let text = "\u{feff}apiVersion: v1\nkind: Pod\n";
        let checked = check_file("m.yaml", text.as_bytes());
        let document = &checked.documents[0];
        assert_eq!(document.start, 3);
        assert_eq!(document.end, text.len());
        assert_eq!((document.line, document.column), (1, 1));
    }
}
