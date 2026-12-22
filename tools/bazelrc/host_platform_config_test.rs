#[cfg(test)]
mod tests {
    use consumer_network::prebuilt_guard_test::assert_reads_only_analysis_inputs;
    use dx_nested::Case;
    use dx_nested::compose;
    use std::collections::BTreeSet;
    use std::env::consts::{ARCH, OS};

    const USER_PATCHES: &str = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

    const BUILD: &str = r#"load("@rules_dx//cc:defs.bzl", "cc_binary")
load(":on_platform.bzl", "on_platform")

cc_binary(
    name = "hello",
    srcs = ["hello.c"],
)

on_platform(
    name = "hello_on_host",
    platform = "@rules_dx//tools/platforms:{host}",
    target = ":hello",
)
"#;

    const ON_PLATFORM: &str = r#"def _to_platform_impl(_settings, attr):
    return {"//command_line_option:platforms": attr.platform}

_to_platform = transition(
    implementation = _to_platform_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _on_platform_impl(ctx):
    return [DefaultInfo(files = ctx.attr.target[0][DefaultInfo].files)]

on_platform = rule(
    implementation = _on_platform_impl,
    attrs = {
        "platform": attr.string(),
        "target": attr.label(cfg = _to_platform),
    },
)
"#;

    type Configured = BTreeSet<(String, String)>;

    fn host() -> String {
        let cpu = match ARCH {
            "aarch64" => "arm64",
            other => other,
        };
        format!("{OS}_{cpu}")
    }

    fn configured(case: &Case, root: &str) -> Configured {
        let expr = format!("deps({root})");
        let run = case.bazel(&[
            "cquery",
            "--color=no",
            "--curses=no",
            "--output=jsonproto",
            "--noproto:locations",
            "--proto:output_rule_attrs=",
            &expr,
        ]);
        assert!(
            run.status.success(),
            "bazel cquery {expr}: {}",
            run.combined()
        );
        let parsed: serde_json::Value = dx_testing::must(
            serde_json::from_str(&run.stdout),
            "parse the cquery jsonproto output",
        );
        parsed["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|result| {
                let name = result["target"]["rule"]["name"].as_str()?;
                let checksum = result["configuration"]["checksum"].as_str()?;
                Some((name.to_owned(), checksum.to_owned()))
            })
            .collect()
    }

    #[test]
    fn host_named_platform_shares_the_host_configuration() {
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let case = Case::consumer_at("host_platform_config", &rules, USER_PATCHES);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        case.write("BUILD.bazel", &BUILD.replace("{host}", &host()));
        case.write("on_platform.bzl", ON_PLATFORM);
        case.write("hello.c", "int main(void) { return 0; }\n");
        let on_host = configured(&case, "//:hello");
        let mut through_platform = configured(&case, "//:hello_on_host");
        assert_reads_only_analysis_inputs(&case, &rules);
        assert!(
            through_platform.iter().any(|(name, _)| name == "//:hello"),
            "//:hello_on_host does not reach //:hello: {through_platform:?}"
        );
        through_platform.retain(|(name, _)| name != "//:hello_on_host");
        let split: Vec<&(String, String)> = through_platform.difference(&on_host).collect();
        assert!(
            split.is_empty(),
            "building for @rules_dx//tools/platforms:{} configures targets the host build does not: {split:?}",
            host()
        );
    }
}
