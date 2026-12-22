use std::io::Write;

use dx_error::code::ErrorCode;
use dx_exec_core::common::check_stdout_write;
use dx_plan::args::Invocation;

use super::pre_exec;

pub(crate) fn execute_explain(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let text = if let Some(name) = invocation.targets.first() {
        let Some(code) = ErrorCode::parse(name) else {
            return pre_exec(
                invocation.output,
                out,
                err,
                &format!("unknown error code {name:?}: run `dx explain` to list the codes"),
            );
        };
        format!(
            "{}\n{}\n\n{}\n",
            headline(code),
            code.explanation(),
            code.next()
        )
    } else {
        ErrorCode::ALL
            .iter()
            .copied()
            .map(headline)
            .collect::<Vec<String>>()
            .concat()
    };
    if let Err(exit) = check_stdout_write(write!(out, "{text}")) {
        return exit;
    }
    0
}

fn headline(code: ErrorCode) -> String {
    format!("{}: {}\n", code.name(), code.summary())
}

#[cfg(test)]
mod tests {
    use crate::adopt::test_support::{invocation, run};
    use dx_error::code::ErrorCode;
    use dx_testing::cli::next_steps;

    fn explain(words: &[&str]) -> (i32, String, String) {
        let scratch = dx_test_scratch::tempdir("dx-adopt-explain-");
        run(&invocation(words), scratch.path())
    }

    #[test]
    fn every_listed_code_explains_itself_and_names_a_next_step() {
        let (code, list, err) = explain(&["explain"]);
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(list.lines().count(), ErrorCode::ALL.len(), "{list}");
        for line in list.lines() {
            let (name, _) = line.split_once(": ").expect("a code and its summary");
            let (page_code, page, page_err) = explain(&["explain", name]);
            assert_eq!(page_code, 0i32, "{page_err}");
            assert_eq!(page.lines().next(), Some(line));
            assert_eq!(next_steps(&page).len(), 1, "{page}");
            assert!(
                page.lines().count() > 4,
                "{name} has no explanation: {page}"
            );
        }
    }

    #[test]
    fn an_unknown_code_is_a_usage_error_that_names_the_list() {
        let (code, out, err) = explain(&["explain", "no_such_code"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(out.is_empty(), "{out}");
        assert!(
            err.contains(r#"unknown error code "no_such_code""#) && err.contains("`dx explain`"),
            "{err}"
        );
    }
}
