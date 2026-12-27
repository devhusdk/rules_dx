use dx_manifest::Error;
use dx_manifest_code::{Item, Kind, List, Reader, Value};

enum Bump {
    Major,
    Minor,
}

fn bumped(version: &str, bump: &Bump) -> Option<String> {
    let release = version.split(['-', '+']).next().unwrap_or_default();
    let parts = release
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let [major, minor, _] = parts.as_slice() else {
        return None;
    };
    Some(match bump {
        Bump::Major => format!("{}.0.0", major.checked_add(1)?),
        Bump::Minor => format!("{major}.{}.0", minor.checked_add(1)?),
    })
}

fn whole<'value>(reader: &Reader<'_>, value: &'value Value) -> Result<&'value str, Error> {
    let Some(version) = value.text() else {
        return Err(reader.logic(value.line, reader.written(value.span.clone())));
    };
    if bumped(version, &Bump::Major).is_none() {
        return Err(reader.error(
            value.line,
            &format!("`{version}` is not a whole version such as `1.2.3`"),
        ));
    }
    Ok(version)
}

fn up_to(reader: &Reader<'_>, value: &Value, bump: &Bump) -> Result<String, Error> {
    let version = whole(reader, value)?;
    let next = bumped(version, bump).unwrap_or_default();
    Ok(format!(">= {version}, < {next}"))
}

fn only(arguments: &List) -> Option<(Option<&str>, &Value)> {
    match arguments.items.as_slice() {
        [item] => Some((item.key.as_ref().map(|key| key.text.as_str()), &item.value)),
        _ => None,
    }
}

pub(crate) fn read(reader: &Reader<'_>, argument: &Item) -> Result<Option<String>, Error> {
    let value = &argument.value;
    if let Some(key) = &argument.key {
        return match key.text.as_str() {
            "from" => up_to(reader, value, &Bump::Major).map(Some),
            "exact" => Ok(Some(format!("= {}", whole(reader, value)?))),
            _ => Ok(None),
        };
    }
    match &value.kind {
        Kind::Pair(low, mark, high) => {
            let operator = if *mark == "..." { "<=" } else { "<" };
            let low = whole(reader, low)?;
            Ok(Some(format!(
                ">= {low}, {operator} {}",
                whole(reader, high)?
            )))
        }
        Kind::Call(name, arguments) => {
            match (name.rsplit('.').next().unwrap_or(name), only(arguments)) {
                ("upToNextMajor", Some((Some("from"), version))) => {
                    up_to(reader, version, &Bump::Major).map(Some)
                }
                ("upToNextMinor", Some((Some("from"), version))) => {
                    up_to(reader, version, &Bump::Minor).map(Some)
                }
                ("exact", Some((None, version))) => {
                    Ok(Some(format!("= {}", whole(reader, version)?)))
                }
                ("branch" | "revision", Some(_)) => Ok(None),
                _ => Err(reader.logic(value.line, reader.written(value.span.clone()))),
            }
        }
        _ => Err(reader.logic(value.line, reader.written(value.span.clone()))),
    }
}

pub(crate) fn write(requirement: &str) -> Result<(String, String), Error> {
    let requirement = requirement.trim();
    let refused = || Error {
        line: None,
        message: format!(
            "Package.swift can't take the version `{requirement}`. Write a whole version such as `1.2.3`, `= 1.2.3` or `>= 1.2.3, < 2.0.0`."
        ),
    };
    let checked = |version: &str| bumped(version, &Bump::Major).ok_or_else(refused);
    if let Some(version) = requirement.strip_prefix('=') {
        let version = version.trim_start_matches('=').trim();
        let _next = checked(version)?;
        return Ok((format!("= {version}"), format!("exact: \"{version}\"")));
    }
    let Some(range) = requirement.strip_prefix(">=") else {
        let next = checked(requirement)?;
        return Ok((
            format!(">= {requirement}, < {next}"),
            format!("from: \"{requirement}\""),
        ));
    };
    let (low, high) = range.split_once(',').ok_or_else(refused)?;
    let (low, high) = (low.trim(), high.trim());
    let major = checked(low)?;
    if let Some(high) = high.strip_prefix("<=") {
        let high = high.trim();
        let _next = checked(high)?;
        return Ok((
            format!(">= {low}, <= {high}"),
            format!("\"{low}\"...\"{high}\""),
        ));
    }
    let high = high.strip_prefix('<').ok_or_else(refused)?.trim();
    let _next = checked(high)?;
    let code = if high == major {
        format!("from: \"{low}\"")
    } else if bumped(low, &Bump::Minor).as_deref() == Some(high) {
        format!(".upToNextMinor(from: \"{low}\")")
    } else {
        format!("\"{low}\"..<\"{high}\"")
    };
    Ok((format!(">= {low}, < {high}"), code))
}

pub(crate) fn moved(requirement: &str, version: &str) -> Option<String> {
    if requirement.starts_with('=') {
        return Some(format!("= {version}"));
    }
    let (low, high) = requirement.strip_prefix(">= ")?.split_once(", < ")?;
    let bump = [Bump::Major, Bump::Minor]
        .into_iter()
        .find(|bump| bumped(low, bump).as_deref() == Some(high))?;
    Some(format!(">= {version}, < {}", bumped(version, &bump)?))
}
