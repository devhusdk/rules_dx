pub const DX_OUTPUT_ENV: &str = "DX_OUTPUT";

pub const ENV_DEFAULTS: [(&str, &str, &str); 1] = [(DX_OUTPUT_ENV, "--output", "mode")];

#[inline]
#[must_use]
pub fn env_string(get: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    get(name).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|&&(key, _)| key == name)
                .map(|&(_, value)| value.to_owned())
        }
    }

    #[test]
    fn env_string_ignores_missing_and_empty_values() {
        let get = env_of(&[(DX_OUTPUT_ENV, "")]);
        assert_eq!(env_string(&get, DX_OUTPUT_ENV), None);
        assert_eq!(env_string(&get, "DX_MISSING"), None);
    }
}
