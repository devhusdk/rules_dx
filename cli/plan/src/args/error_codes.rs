use core::fmt::Write as _;

use dx_error::code::ErrorCode;

use super::reference::escaped;

const INTRO: &str = "# Error Codes

Use this page to find out what a dx error code means and what to do next. When
a command fails, dx prints the code after `dx: `. `dx explain` prints the same
facts in your terminal:
";

const TABLE: &str = "
The cause names the part that failed. With `--output json`, it is the `cause` of
the `error` event.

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
            "\n## `{}`\n\n{}\n\n{}\n\n- Cause: `{}`\n- Next: {}\n",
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
    use super::*;

    #[test]
    fn every_code_has_one_heading_above_its_cause_explanation_and_next_step() {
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

    #[test]
    fn an_address_becomes_a_link_and_the_text_around_it_is_escaped() {
        assert_eq!(
            prose("See <a> (https://example.com/a_b.html). Run `dx <b>`."),
            "See \\<a\\> \\(<https://example.com/a_b.html>\\)\\. Run `dx <b>`\\."
        );
    }
}
