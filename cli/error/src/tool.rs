use crate::stdio::eprint_line;
use std::fs;

#[derive(Debug, Eq, PartialEq)]
pub struct Failure {
    pub code: u8,
    pub message: String,
}

pub type Outcome = Result<u8, Failure>;

#[inline]
pub fn missing<M>(message: M) -> Failure
where
    M: Into<String>,
{
    Failure {
        code: 127,
        message: message.into(),
    }
}

#[inline]
pub fn reject<M>(message: M) -> Failure
where
    M: Into<String>,
{
    Failure {
        code: 1,
        message: message.into(),
    }
}

#[inline]
pub fn usage<M>(message: M) -> Failure
where
    M: Into<String>,
{
    Failure {
        code: 2,
        message: message.into(),
    }
}

#[inline]
pub fn expand_arguments(args: &[String]) -> Result<Vec<String>, Failure> {
    let mut expanded = Vec::with_capacity(args.len());
    for arg in args {
        match arg.strip_prefix('@') {
            Some(path) => {
                let text = fs::read_to_string(path)
                    .map_err(|error| reject(format!("cannot read {path}: {error}")))?;
                expanded.extend(text.lines().map(str::to_owned));
            }
            None => expanded.push(arg.clone()),
        }
    }
    Ok(expanded)
}

#[inline]
#[must_use]
pub fn report(prefix: &str, outcome: Outcome) -> u8 {
    outcome.unwrap_or_else(|failure| {
        eprint_line(format_args!("{prefix}: {}", failure.message));
        failure.code
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn an_argument_file_stands_for_its_lines() {
        let dir = dx_test_scratch::tempdir("error-arguments");
        dx_test_scratch::write_file(dir.path(), "args", "--name\n\n@literal\n");
        let file = format!("@{}", dir.path().join("args").display());
        assert_eq!(
            expand_arguments(&argv(&["first", &file, "last"])),
            Ok(argv(&["first", "--name", "", "@literal", "last"]))
        );
    }

    #[test]
    fn an_argument_file_that_cannot_be_read_is_named() {
        let dir = dx_test_scratch::tempdir("error-no-arguments");
        let absent = dir.path().join("absent").display().to_string();
        let failure = expand_arguments(&argv(&[&format!("@{absent}")])).expect_err("absent");
        assert_eq!(failure.code, 1);
        assert!(failure.message.contains(&absent), "{}", failure.message);
    }

    #[test]
    fn a_reported_tool_exits_with_its_own_code() {
        let failure = Failure {
            code: 65,
            message: "rejected by the service".to_owned(),
        };
        assert_eq!(report("dx-tool", Ok(3)), 3);
        assert_eq!(report("dx-tool", Err(failure)), 65);
    }
}
