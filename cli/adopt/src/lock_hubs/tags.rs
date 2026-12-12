use dx_module_bazel::{Arg, NewTag};

const BUILD_SCRIPT_CC_ENV: [&str; 11] = [
    "CC_PREFER_CLANG_CL_OVER_MSVC",
    "CFLAGS",
    "CXXFLAGS",
    "HOST_AR",
    "HOST_CC",
    "HOST_CFLAGS",
    "HOST_CXX",
    "HOST_CXXFLAGS",
    "TARGET_AR",
    "TARGET_CC",
    "TARGET_CXX",
];

pub(super) fn build_script_cc_env_annotation(repo: &str) -> NewTag {
    let env = BUILD_SCRIPT_CC_ENV
        .iter()
        .map(|var| (var.to_string(), format!("$(DX_BS_{var})")))
        .collect();
    tag(
        "annotation",
        vec![
            ("build_script_env", Arg::Dict(env)),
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
