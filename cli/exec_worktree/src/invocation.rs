use alloc::borrow::Cow;

use dx_output::OutputMode;
use dx_plan::args::Invocation;

pub(crate) fn misplaced_flag(invocation: &Invocation, sub: &str) -> Option<&'static str> {
    if invocation.create.is_some() && sub != "add" {
        return Some("--create");
    }
    if invocation.force && sub != "release" && sub != "add" {
        return Some("--force");
    }
    if invocation.disk && sub != "list" {
        return Some("--disk");
    }
    if invocation.bases && sub != "prune" {
        return Some("--bases");
    }
    if invocation.download_age.is_some() && sub != "prune" {
        return Some("--download-age");
    }
    if invocation.apply && sub != "prune" {
        return Some("--apply");
    }
    if invocation.path_only && sub != "add" {
        return Some("--path-only");
    }
    None
}

pub(crate) fn path_only_output(invocation: &Invocation) -> Cow<'_, Invocation> {
    if !invocation.path_only || quiet_text(invocation) {
        return Cow::Borrowed(invocation);
    }
    let mut quiet = invocation.clone();
    quiet.output = OutputMode::Text { quiet: true };
    Cow::Owned(quiet)
}

pub(crate) fn quiet_text(invocation: &Invocation) -> bool {
    invocation.output == OutputMode::Text { quiet: true }
}
