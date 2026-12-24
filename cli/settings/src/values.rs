use crate::table::{AttrSpec, Kind};
use crate::tags::Attr;

fn is_plain_path(path: &str) -> bool {
    !path.contains('\\')
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".." | "..."))
}

fn is_target(label: &str) -> bool {
    label.strip_prefix("//").is_some_and(|rest| {
        rest.split_once(':').is_some_and(|(package, name)| {
            !label.contains(char::is_whitespace)
                && !name.contains(':')
                && !matches!(name, "*" | "all" | "all-targets")
                && is_plain_path(name)
                && (package.is_empty() || is_plain_path(package))
        })
    })
}

fn is_header(name: &str) -> bool {
    name.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

fn first_misfit(items: &[String], fits: impl Fn(&str) -> bool) -> Option<String> {
    items.iter().find(|item| !fits(item)).cloned()
}

pub(crate) fn misfit(spec: &AttrSpec, attr: &Attr) -> Option<String> {
    match (spec.kind, attr) {
        (Kind::Percent, &Attr::Number(number)) => {
            (!(0..=100).contains(&number)).then(|| number.to_string())
        }
        (Kind::Choice(choices), Attr::Text(text)) => {
            (!text.is_empty() && !choices.contains(&text.as_str())).then(|| text.clone())
        }
        (Kind::Header, Attr::Text(text)) => (!is_header(text)).then(|| text.clone()),
        (Kind::Paths, Attr::List(paths)) => first_misfit(paths, |path| {
            is_plain_path(path.strip_suffix('/').unwrap_or(path))
        }),
        (Kind::Targets, Attr::List(targets)) => first_misfit(targets, is_target),
        _ => None,
    }
}
