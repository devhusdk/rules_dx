use crate::Content;
use toml_edit::{Document, Item};

const OTHER_TOOLS: [&str; 2] = ["pdm", "poetry"];
const PACKAGE_LISTS: [&str; 2] = ["dependencies", "optional-dependencies"];

pub(crate) fn content(text: &str) -> Content {
    let Ok(doc) = Document::parse(text) else {
        return Content::Code;
    };
    let tool = |name: &str| doc.get("tool").and_then(|tools| tools.get(name)).is_some();
    let project = doc.get("project");
    let filled_in = project
        .and_then(|project| project.get("dynamic"))
        .and_then(Item::as_array)
        .is_some_and(|dynamic| {
            dynamic
                .iter()
                .filter_map(|field| field.as_str())
                .any(|field| PACKAGE_LISTS.contains(&field))
        });
    if filled_in || OTHER_TOOLS.into_iter().any(tool) {
        Content::Code
    } else if project.is_some() || doc.contains_key("dependency-groups") || tool("uv") {
        Content::Plain
    } else {
        Content::Settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pyproject_is_code_when_another_tool_owns_its_packages() {
        for (text, expected) in [
            ("[project]\nname = \"a\"\n", Content::Plain),
            (
                "[project]\nname = \"a\"\ndynamic = [\"version\"]\n",
                Content::Plain,
            ),
            (
                "[project]\nname = \"a\"\ndynamic = [\"dependencies\"]\n",
                Content::Code,
            ),
            ("[dependency-groups]\ndev = []\n", Content::Plain),
            ("[tool.uv]\npackage = false\n", Content::Plain),
            ("[tool.poetry]\nname = \"a\"\n", Content::Code),
            ("[project]\nname = \"a\"\n\n[tool.pdm]\n", Content::Code),
            ("[tool.ruff]\nline-length = 100\n", Content::Settings),
            (
                "[build-system]\nrequires = [\"setuptools\"]\n",
                Content::Settings,
            ),
            ("[project\n", Content::Code),
        ] {
            assert_eq!(content(text), expected, "{text}");
        }
    }
}
