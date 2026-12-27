use crate::scan::{Cursor, unescaped};
use crate::{Error, checked};

#[inline]
pub fn strings(text: &str) -> Result<Vec<String>, Error> {
    let mut cursor = Cursor::new(checked(text)?);
    let mut found = Vec::new();
    while let Some(ch) = cursor.peek() {
        let rest = cursor.rest();
        if rest.starts_with("//") {
            let _comment = cursor.rest_of_line();
        } else if rest.starts_with("/*") {
            let _comment = cursor.between("/*", "*/")?;
        } else if rest.starts_with("'''") {
            let mut value = cursor.between("'''", "'''")?.to_owned();
            while cursor.eat("'") {
                value.push('\'');
            }
            found.push(value);
        } else if ch == '\'' {
            found.push(unescaped(cursor.quoted('\'')?));
        } else {
            let _other = cursor.skip(ch.len_utf8());
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_skip_comments() {
        assert_eq!(
            strings(
                "module a 'br:x/y:1' = {} // 'b'\n/* 'c' */ var d = ['', 'it\\'s', '''\ne's // f''']"
            ),
            Ok(["br:x/y:1", "", "it's", "\ne's // f"]
                .map(str::to_owned)
                .to_vec())
        );
    }

    #[test]
    fn unclosed_text_is_an_error_with_its_line() {
        for text in ["\nvar a = 'b", "\n/* a", "\nvar a = '''b''"] {
            assert_eq!(strings(text).expect_err(text).line(), Some(2), "{text}");
        }
    }
}
