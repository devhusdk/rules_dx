#[cfg(test)]
#[path = "lang_tests.rs"]
mod lang_tests;

pub(crate) const COVERED_LANGUAGES: &[(&str, LineComment)] = &[
    (".rs", LineComment::SlashSlash),
    (".go", LineComment::SlashSlash),
    (".py", LineComment::Hash),
    (".rb", LineComment::Hash),
    (".rake", LineComment::Hash),
    (".rego", LineComment::Hash),
    (".ru", LineComment::Hash),
    (".d", LineComment::SlashSlash),
    (".pl", LineComment::Hash),
    (".pm", LineComment::Hash),
    (".psgi", LineComment::Hash),
    (".ps1", LineComment::Hash),
    (".psm1", LineComment::Hash),
    (".php", LineComment::SlashSlash),
    (".jl", LineComment::Hash),
    (".erl", LineComment::Percent),
    (".hrl", LineComment::Percent),
    (".hs", LineComment::DashDash),
    (".lua", LineComment::DashDash),
    (".ml", LineComment::ParenStar),
    (".js", LineComment::SlashSlash),
    (".jsx", LineComment::SlashSlash),
    (".mjs", LineComment::SlashSlash),
    (".cjs", LineComment::SlashSlash),
    (".ts", LineComment::SlashSlash),
    (".tsx", LineComment::SlashSlash),
    (".mts", LineComment::SlashSlash),
    (".cts", LineComment::SlashSlash),
    (".java", LineComment::SlashSlash),
    (".kt", LineComment::SlashSlash),
    (".kts", LineComment::SlashSlash),
    (".scala", LineComment::SlashSlash),
    (".sc", LineComment::SlashSlash),
    (".cs", LineComment::SlashSlash),
    (".fs", LineComment::SlashSlash),
    (".fsi", LineComment::SlashSlash),
    (".fsx", LineComment::SlashSlash),
    (".c", LineComment::SlashSlash),
    (".cc", LineComment::SlashSlash),
    (".cpp", LineComment::SlashSlash),
    (".cxx", LineComment::SlashSlash),
    (".h", LineComment::SlashSlash),
    (".hh", LineComment::SlashSlash),
    (".hpp", LineComment::SlashSlash),
    (".hxx", LineComment::SlashSlash),
    (".inl", LineComment::SlashSlash),
    (".ipp", LineComment::SlashSlash),
    (".m", LineComment::SlashSlash),
    (".mm", LineComment::SlashSlash),
    (".zig", LineComment::SlashSlash),
    (".swift", LineComment::SlashSlash),
    (".dart", LineComment::SlashSlash),
    (".cu", LineComment::SlashSlash),
    (".cuh", LineComment::SlashSlash),
    (".ex", LineComment::Hash),
    (".exs", LineComment::Hash),
    (".f", LineComment::Bang),
    (".for", LineComment::Bang),
    (".fpp", LineComment::Bang),
    (".f90", LineComment::Bang),
    (".f95", LineComment::Bang),
    (".f03", LineComment::Bang),
    (".f08", LineComment::Bang),
];

const DECLARATION_SUFFIXES: &[&str] = &[".d.ts", ".d.mts", ".d.cts"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LineComment {
    Bang,
    DashDash,
    Hash,
    ParenStar,
    Percent,
    SlashSlash,
}

pub(crate) fn has_suffix(path: &str, suffix: &str) -> bool {
    path.len()
        .checked_sub(suffix.len())
        .and_then(|start| path.as_bytes().get(start..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix.as_bytes()))
}

pub(crate) fn line_comment_syntax(path: &str) -> Option<LineComment> {
    if DECLARATION_SUFFIXES
        .iter()
        .any(|suffix| has_suffix(path, suffix))
    {
        return None;
    }
    COVERED_LANGUAGES
        .iter()
        .find(|&&(extension, _)| has_suffix(path, extension))
        .map(|&(_, syntax)| syntax)
}

#[must_use]
#[inline]
pub fn is_covered_language(path: &str) -> bool {
    line_comment_syntax(path).is_some()
}
