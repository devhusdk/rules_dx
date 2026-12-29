use crate::Error;

#[must_use]
#[inline]
pub fn url(repository: &str) -> String {
    format!("{repository}/info/refs?service=git-upload-pack")
}

#[inline]
pub fn commit(advertised: &[u8], wanted: &str) -> Result<Option<String>, Error> {
    let mut rest = advertised;
    while !rest.is_empty() {
        let (size, body) = rest.split_at_checked(4).ok_or_else(malformed)?;
        let length = str::from_utf8(size)
            .ok()
            .and_then(|digits| usize::from_str_radix(digits, 16).ok())
            .ok_or_else(malformed)?;
        let Some(payload) = length.checked_sub(4) else {
            rest = body;
            continue;
        };
        let (line, after) = body.split_at_checked(payload).ok_or_else(malformed)?;
        let text = String::from_utf8_lossy(line);
        let named = text.split(['\0', '\n']).next().unwrap_or_default();
        if let Some((sha, name)) = named.split_once(' ')
            && name == wanted
        {
            return if sha.len() >= 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Ok(Some(sha.to_owned()))
            } else {
                Err(malformed())
            };
        }
        rest = after;
    }
    Ok(None)
}

fn malformed() -> Error {
    Error::new("the answer is not a list of git references")
}
