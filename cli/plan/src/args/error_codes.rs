use core::fmt::Write as _;

use dx_error::code::ErrorCode;

use super::reference::escaped;

const INTRO: &str = "# Error Codes

Use this page to find out what a dx error code means and what to do next. When
a command fails, dx prints the code after `dx: `. `dx explain` prints the
explanation and the next step of one code in your terminal:
";

const TABLE: &str = "
\"Above\" in an entry means what the failed command printed in your terminal.

The category names the part that failed. With `--output json`, it is the `cause`
of the `error` event.

| Code | What went wrong |
| --- | --- |
";

#[must_use]
#[inline]
pub fn error_code_reference() -> String {
    let mut page = INTRO.to_owned();
    write!(
        page,
        "\n```sh\ndx explain {}\n```\n{TABLE}",
        ErrorCode::LockStale.name()
    )
    .unwrap_or_default();
    for code in ErrorCode::ALL {
        writeln!(
            page,
            "| [`{name}`](#{name}) | {} |",
            prose(code.summary()).replace('|', "\\|"),
            name = code.name(),
        )
        .unwrap_or_default();
    }
    for code in ErrorCode::ALL {
        write!(
            page,
            "\n## `{}`\n\n{}\n\n{}\n\n- Category: `{}`\n- Next: {}\n",
            code.name(),
            prose(code.summary()),
            prose(code.explanation()),
            code.cause().name(),
            prose(code.step()),
        )
        .unwrap_or_default();
    }
    page
}

fn prose(text: &str) -> String {
    let Some((before, rest)) = text.split_once("https://") else {
        return escaped(text);
    };
    let word = rest.split_whitespace().next().unwrap_or_default();
    let address = word.trim_end_matches(['.', ',', ')']);
    let after = rest.strip_prefix(address).unwrap_or_default();
    format!("{}<https://{address}>{}", escaped(before), prose(after))
}

#[cfg(test)]
mod tests {
    use super::super::{ArgsError, parse};
    use super::*;

    #[test]
    fn every_code_has_one_heading_above_its_category_explanation_and_next_step() {
        let page = error_code_reference();
        let sections: Vec<(&str, &str)> = page
            .split("\n## ")
            .skip(1)
            .filter_map(|section| section.split_once('\n'))
            .collect();
        for code in ErrorCode::ALL {
            let heading = format!("`{}`", code.name());
            let bodies: Vec<&str> = sections
                .iter()
                .filter(|(title, _)| *title == heading)
                .map(|(_, body)| *body)
                .collect();
            let [body] = bodies.as_slice() else {
                panic!("{heading} has {} headings", bodies.len());
            };
            for fact in [
                prose(code.explanation()),
                format!("`{}`", code.cause().name()),
                prose(code.step()),
            ] {
                assert!(body.contains(&fact), "{heading} lacks {fact}");
            }
        }
    }

    fn commands_in(text: &str) -> impl Iterator<Item = &str> {
        text.split('`')
            .skip(1)
            .step_by(2)
            .filter(|span| span.starts_with("dx "))
    }

    fn sample_words(command: &str) -> Vec<String> {
        let mut filled = command.to_owned();
        for (placeholder, value) in [
            ("<crash file>", "crash"),
            ("<YYYY-MM-DD>", "2999-01-01"),
            ("<shell>", "bash"),
            ("<version>", "1.2.3"),
            ("<set:package>", "npm:left-pad"),
            ("<set>", "npm"),
            ("<label>", "//app:server"),
            ("<target>", "//app:server"),
        ] {
            filled = filled.replace(placeholder, value);
        }
        filled
            .split_whitespace()
            .skip(1)
            .map(str::to_owned)
            .collect()
    }

    fn runs(command: &str) -> bool {
        matches!(
            parse(&sample_words(command)),
            Ok(_) | Err(ArgsError::Help { .. })
        )
    }

    fn exists(command: &str) -> bool {
        runs(command)
            || matches!(
                parse(&sample_words(command)),
                Err(ArgsError::MissingValue { .. })
            )
    }

    #[test]
    fn every_command_in_an_entry_exists_and_every_next_step_runs() {
        for code in ErrorCode::ALL {
            for command in [code.summary(), code.explanation()]
                .into_iter()
                .flat_map(commands_in)
            {
                assert!(exists(command), "{}: `{command}`", code.name());
            }
            for command in commands_in(code.step()) {
                assert!(runs(command), "{}: `{command}`", code.name());
            }
        }
        for command in ["dx version", "dx sync --no-such-flag", "dx worktree bogus"] {
            assert!(!exists(command), "`{command}`");
        }
    }

    #[test]
    fn an_address_becomes_a_link_and_the_text_around_it_is_escaped() {
        assert_eq!(
            prose("See <a> (https://example.com/a_b.html). Run `dx <b>`."),
            "See \\<a\\> \\(<https://example.com/a_b.html>\\)\\. Run `dx <b>`\\."
        );
    }
}
