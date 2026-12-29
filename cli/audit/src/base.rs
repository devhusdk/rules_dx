use alloc::collections::BTreeSet;

use serde::Deserialize;

const PERMISSIVE_RATINGS: [&str; 4] = ["Model", "Gold", "Silver", "Bronze"];
const PERMISSIVE_BESIDES_BLUEOAK: [&str; 1] = ["Artistic-1.0-Perl"];

#[derive(Deserialize)]
struct Rating {
    name: String,
    licenses: Vec<RatedLicense>,
}

#[derive(Deserialize)]
struct RatedLicense {
    id: String,
}

pub(crate) fn permissive_ids() -> Result<BTreeSet<String>, serde_json::Error> {
    let ratings: Vec<Rating> = serde_json::from_str(include_str!(env!("DX_BLUEOAK_LICENSES")))?;
    Ok(ratings
        .into_iter()
        .filter(|rating| PERMISSIVE_RATINGS.contains(&rating.name.as_str()))
        .flat_map(|rating| rating.licenses)
        .map(|license| license.id)
        .chain(PERMISSIVE_BESIDES_BLUEOAK.map(str::to_owned))
        .collect())
}

pub(crate) fn base_text(file: &str) -> Option<&'static str> {
    match file {
        "licenses" => Some(include_str!("../base/licenses.toml")),
        "security" => Some(include_str!("../base/security.toml")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exception;
    use crate::license_policy;

    #[test]
    fn every_base_parses_and_has_no_entries() {
        let base = base_text("security").expect("security base");
        let security = exception::load_security(Some(base)).expect("parses");
        assert!(security.exceptions.is_empty() && security.packages.is_empty());
        let base_2 = base_text("licenses").expect("licenses base");
        let licenses = license_policy::load_licenses(Some(base_2)).expect("parses");
        assert!(licenses.exceptions.is_empty() && licenses.inventory.is_empty());
    }
}
