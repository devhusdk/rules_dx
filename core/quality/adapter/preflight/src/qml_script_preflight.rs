use quality_manifest::problem::Problem;

const DIRECTIVES: &[&str] = &[".import", ".pragma"];

fn skip_comments(text: &str) -> &str {
    let mut rest = text.trim_start();
    loop {
        let after = if let Some(line) = rest.strip_prefix("//") {
            line.split_once('\n').map_or("", |(_, after)| after)
        } else if let Some(block) = rest.strip_prefix("/*") {
            block.split_once("*/").map_or("", |(_, after)| after)
        } else {
            return rest;
        };
        rest = after.trim_start();
    }
}

#[must_use]
pub fn check_script(bytes: &[u8]) -> Option<Problem> {
    let text = core::str::from_utf8(bytes).ok()?;
    let code = skip_comments(text.strip_prefix('\u{feff}').unwrap_or(text));
    let directive = DIRECTIVES.iter().find(|name| {
        code.strip_prefix(**name)
            .is_some_and(|after| after.starts_with(char::is_whitespace))
    })?;
    Some(Problem::on_file(
        "qml-script-directive",
        format!(
            "not checked by this tool: the file starts with the QML directive {directive}, which is not JavaScript"
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::check_script;

    #[test]
    fn only_a_directive_before_the_first_statement_stops_the_check() {
        for (text, named) in [
            (".pragma library\nvar a = 1;\n", true),
            ("\u{feff}.pragma library\n", true),
            (
                "// Why: shared.\r\n/* .pragma\n */\n.import \"a.js\" as A\n",
                true,
            ),
            ("var a = b\n.pragma ();\n", false),
            (".pragmatic\n", false),
            ("// .pragma library\n", false),
            ("/* open .pragma library\n", false),
            ("", false),
        ] {
            assert_eq!(check_script(text.as_bytes()).is_some(), named, "{text:?}");
        }
        assert!(check_script(b".pragma library\n\xff").is_none());
    }
}
