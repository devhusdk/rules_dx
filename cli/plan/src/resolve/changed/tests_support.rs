use crate::resolve::{FakeQuery, QueryResult};
use dx_adopt::dependency_sets::Ecosystem;

pub(super) const ROOT_BUILD: &str = "package(default_visibility = [\"//visibility:public\"])\n\
filegroup(name = \"a\", srcs = [\"a.txt\"])\n\
filegroup(name = \"b\", srcs = [\"b.txt\"])\n";

pub(super) fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

pub(super) fn graph(rules: &[(&str, &[&str])]) -> QueryResult {
    let lines: Vec<String> = rules
        .iter()
        .map(|entry| {
            let (name, inputs) = (&entry.0, &entry.1);
            serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleInput": inputs}})
                .to_string()
        })
        .collect();
    FakeQuery::ok(&lines.join("\n"))
}

pub(super) fn graph_with_kinds(rules: &[(&str, &str, &[&str])]) -> QueryResult {
    let lines: Vec<String> = rules
        .iter()
        .map(|entry| { let (name, class, inputs) = (&entry.0, &entry.1, &entry.2);
            serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleClass": class, "ruleInput": inputs}})
                .to_string()
        })
        .collect();
    FakeQuery::ok(&lines.join("\n"))
}

pub(super) fn change(path: &str, kind: dx_adopt::ChangeKind) -> dx_adopt::GitChange {
    dx_adopt::GitChange {
        path: path.to_owned(),
        from: None,
        kind,
    }
}

pub(super) fn renamed(from: &str, path: &str) -> dx_adopt::GitChange {
    dx_adopt::GitChange {
        path: path.to_owned(),
        from: Some(from.to_owned()),
        kind: dx_adopt::ChangeKind::Renamed,
    }
}
