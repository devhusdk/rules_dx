#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Expectation {
    Fails,
    WarnsOnce,
}

impl Expectation {
    #[inline]
    pub fn parse(word: &str) -> Result<Self, String> {
        match word {
            "fails" => Ok(Self::Fails),
            "warns-once" => Ok(Self::WarnsOnce),
            other => Err(format!("unknown mode `{other}`; use fails or warns-once")),
        }
    }
}

#[inline]
pub fn judge(
    expectation: Expectation,
    succeeded: bool,
    needle: &str,
    output: &str,
) -> Result<(), String> {
    let count = output.matches(needle).count();
    match expectation {
        Expectation::Fails if succeeded => Err("the run succeeded but must fail".to_owned()),
        Expectation::Fails if count == 0 => Err(format!("the failure never says `{needle}`")),
        Expectation::WarnsOnce if !succeeded => Err("the run failed but must succeed".to_owned()),
        Expectation::WarnsOnce if count != 1 => {
            Err(format!("`{needle}` appears {count} times; expected once"))
        }
        Expectation::Fails | Expectation::WarnsOnce => Ok(()),
    }
}
