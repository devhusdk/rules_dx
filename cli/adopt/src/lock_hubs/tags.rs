use std::collections::BTreeMap;

use dx_module_bazel::{Arg, NewTag};

const BUILD_SCRIPT_CC_ENV: &str = env!("DX_BUILD_SCRIPT_CC_ENV");

pub(super) fn build_script_cc_env_annotation(repo: &str) -> NewTag {
    let env: BTreeMap<String, String> =
        serde_json::from_str(BUILD_SCRIPT_CC_ENV).unwrap_or_default();
    tag(
        "annotation",
        vec![
            ("build_script_env", Arg::Dict(env.into_iter().collect())),
            (
                "build_script_toolchains",
                Arg::List(vec![format!("@{repo}//rust:build_script_cc_env")]),
            ),
            ("crate", string("*")),
        ],
    )
}

pub(super) fn string(value: &str) -> Arg {
    Arg::Str(value.to_owned())
}

pub(super) fn tag(name: &str, args: Vec<(&str, Arg)>) -> NewTag {
    NewTag {
        name: name.to_owned(),
        args: args
            .into_iter()
            .map(|(key, arg)| (key.to_owned(), arg))
            .collect(),
    }
}
