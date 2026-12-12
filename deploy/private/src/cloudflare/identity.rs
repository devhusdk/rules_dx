pub(crate) fn pages_intent(branch: &str, production_branch: &str) -> &'static str {
    if branch == production_branch {
        "production"
    } else {
        "preview"
    }
}

pub(super) fn pages_name_ok(value: &str, max: usize, allowed: impl Fn(char) -> bool) -> bool {
    !value.is_empty() && value.len() <= max && value.chars().all(allowed)
}

pub(crate) fn pages_identity_error(
    account_id: &str,
    project: &str,
    branch: &str,
    production_branch: &str,
) -> Option<String> {
    if account_id.len() != 32
        || !account_id
            .chars()
            .all(|ch| matches!(ch, '0'..='9' | 'a'..='f'))
    {
        return Some(format!(
            "invalid account_id '{account_id}': want 32 lowercase hex characters"
        ));
    }
    let project_ok = pages_name_ok(project, 58, |ch| {
        ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'
    }) && !project.starts_with('-')
        && !project.ends_with('-');
    if !project_ok {
        return Some(format!(
            "invalid project '{project}': want 1-58 characters of [a-z0-9-] that start and end with a letter or digit"
        ));
    }
    for (what, value) in [("branch", branch), ("production_branch", production_branch)] {
        let ok = pages_name_ok(value, 100, |ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '/')
        }) && !value.starts_with('-')
            && !value.starts_with('/')
            && !value.ends_with('/')
            && !value.contains("..")
            && !value.contains("//");
        if !ok {
            return Some(format!(
                "invalid {what} '{value}': want 1-100 characters of [A-Za-z0-9._/-] with no leading '-' and no '..'"
            ));
        }
    }
    None
}
