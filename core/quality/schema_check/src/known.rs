use jsonschema::Validator;
use serde_json::Value;

use crate::node::{At, INVALID, Problem};

pub(crate) struct Known {
    name: &'static str,
    schema: &'static str,
}

const ACTION: Known = Known {
    name: "GitHub Actions metadata",
    schema: include_str!(env!("DX_ACTION_SCHEMA")),
};

const COMPOSE: Known = Known {
    name: "Compose",
    schema: include_str!(env!("DX_COMPOSE_SCHEMA")),
};

const DEPENDABOT: Known = Known {
    name: "Dependabot",
    schema: include_str!(env!("DX_DEPENDABOT_SCHEMA")),
};

const ACTIONS: &str = ".github/actions";

pub(crate) fn of(path: &str) -> Option<&'static Known> {
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    match name {
        "action.yml" | "action.yaml" => (directory.is_empty()
            || directory
                .strip_prefix(ACTIONS)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
        .then_some(&ACTION),
        "dependabot.yml" | "dependabot.yaml" => (directory == ".github").then_some(&DEPENDABOT),
        "compose.yaml"
        | "compose.yml"
        | "compose.override.yaml"
        | "compose.override.yml"
        | "docker-compose.yaml"
        | "docker-compose.yml"
        | "docker-compose.override.yaml"
        | "docker-compose.override.yml" => Some(&COMPOSE),
        _ => None,
    }
}

impl Known {
    pub(crate) fn validator(&self) -> Result<Validator, Problem> {
        let unusable = |detail: String| {
            Problem::new(
                At::START,
                INVALID,
                format!(
                    "not validated: the {} schema is not usable: {detail}",
                    self.name
                ),
            )
        };
        let schema: Value =
            serde_json::from_str(self.schema).map_err(|err| unusable(err.to_string()))?;
        jsonschema::options()
            .should_validate_formats(true)
            .build(&schema)
            .map_err(|err| unusable(err.to_string()))
    }
}
