use crate::stdio::eprint_line;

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
