#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::assert_exit_code;
    use dx_testing::env_file;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::LazyLock;

    static FINDINGS: LazyLock<String> = LazyLock::new(|| {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        fs::write(scratch.path().join("part.jl"), "part() = 1\n").unwrap();
        run_with_helper(
            scratch.path(),
            &[
                (
                    "buggy.jl",
                    "module Buggy\nfunction total(x)\n    return x + missing_global\nend\nend\n",
                ),
                ("broken.jl", "module Broken\nadd(a, b) = (a + b\nend\n"),
                (
                    "maybe.jl",
                    "module Maybe\npick(x::Union{Int,Missing}) = x == 1 ? 1 : 2\nend\n",
                ),
                (
                    "mapped.jl",
                    "module Mapped\ninclude(identity, \"part.jl\")\nend\n",
                ),
                ("load.jl", "module Load\nusing Absent\nend\n"),
                (
                    "calls.jl",
                    concat!(
                        "module Calls\n",
                        "using Helper\n",
                        "in_base() = sum([\"a\"])\n",
                        "in_package() = Helper.double(\"a\" => 1)\n",
                        "in_union(x::Union{Int,Nothing}) = Helper.double(x)\n",
                        "end\n"
                    ),
                ),
            ],
        )
    });

    fn finding(kind: &str) -> &'static str {
        let kind = format!("\"kind\":\"{kind}\"");
        FINDINGS
            .lines()
            .find(|line| line.contains(&kind))
            .unwrap_or_else(|| panic!("{kind}: {}", *FINDINGS))
    }

    fn run_with_helper(dir: &Path, sources: &[(&str, &str)]) -> String {
        let library = dir.join("dx-jet/rf/lib");
        fs::create_dir_all(&library).unwrap();
        fs::write(
            library.join("Helper.jl"),
            concat!(
                "module Helper\n",
                "always_broken(path::String) = isempty(path) ? missing_in_helper : path\n",
                "first_letter(text) = match(r\"[a-z]\", text)[1]\n",
                "double(x) = x * 2\n",
                "end\n"
            ),
        )
        .unwrap();
        let (mut command, report) = jet(dir, &["lib"], sources);
        let out = command.run_output().unwrap();
        assert_exit_code(&out, 0);
        fs::read_to_string(report).unwrap()
    }

    fn jet(dir: &Path, includes: &[&str], sources: &[(&str, &str)]) -> (Command, PathBuf) {
        let mut roots = Vec::new();
        for &(name, source) in sources {
            fs::write(dir.join(name), source).unwrap_or_else(|error| panic!("{name}: {error}"));
            roots.push(format!("\"{name}\""));
        }
        let config = dir.join("config.toml");
        let settings = format!("includes = {includes:?}\nroots = [{}]\n", roots.join(", "));
        fs::write(&config, settings).unwrap_or_else(|error| panic!("config: {error}"));
        let report = dir.join("report.json");
        let mut command = Command::new(env_file("JULIA_JET"));
        let _args = command
            .arg("--config")
            .arg(&config)
            .arg("--scratch")
            .arg(dir)
            .arg("--report")
            .arg(&report)
            .env("TMPDIR", dir);
        (command, report)
    }

    #[test]
    fn code_without_errors_of_its_own_gives_an_empty_report() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        let report = run_with_helper(
            scratch.path(),
            &[
                ("clean.jl", "module Clean\nadd(a, b) = a + b\nend\n"),
                (
                    "error_a_library_has_for_every_caller.jl",
                    concat!(
                        "module Source\n",
                        "using Helper\n",
                        "broken(path) = Helper.always_broken(path)\n",
                        "letter(text::String) = Helper.first_letter(text)\n",
                        "end\n"
                    ),
                ),
                (
                    "error_from_a_guess_at_an_untyped_argument.jl",
                    concat!(
                        "module Source\n",
                        "find(cart, name) = findfirst(item -> item.name == name, cart.items)\n",
                        "is_all(name) = name == :all ? 1 : 2\n",
                        "end\n",
                        "got = Source.is_all(:all)\n",
                        "got == 1 || println(got)\n"
                    ),
                ),
                (
                    "function_written_to_throw.jl",
                    "module Source\nreject(x) = throw(ArgumentError(string(x)))\nend\n",
                ),
                (
                    "documented_method_of_a_type_alias_with_a_free_parameter.jl",
                    concat!(
                        "module Source\n",
                        "const Short = Dict{K,Int} where {K}\n",
                        "Long = Dict{K,V} where {K} where {V<:Real}\n",
                        "\"Counts.\"\n",
                        "count_all(x::Short) = length(x)\n",
                        "\"Sizes.\"\n",
                        "size_all(x::Long) = length(x)\n",
                        "end\n"
                    ),
                ),
            ],
        );
        assert_eq!(report, "");
    }

    #[test]
    fn undefined_global_is_reported_at_its_line() {
        let body = finding("UndefVarError");
        assert!(body.contains("\"v\":1"), "{body}");
        assert!(body.contains("buggy.jl\",\"line\":3"), "{body}");
    }

    #[test]
    fn package_that_does_not_load_is_reported_with_the_whole_error() {
        let found = finding("ActualErrorWrapped");
        assert!(found.contains("load.jl\",\"line\":2"), "{found}");
        assert!(
            found.contains("Package Absent not found in current path. - Run "),
            "{found}"
        );
    }

    #[test]
    fn syntax_error_is_reported_in_one_line_without_the_source() {
        let body = finding("ParseError");
        assert!(body.contains("\"message\":\"Syntax error: "), "{body}");
        assert!(!FINDINGS.contains("module Broken"), "{}", *FINDINGS);
    }

    #[test]
    fn branch_on_a_possibly_missing_comparison_is_reported() {
        let found = finding("NonBooleanCondError");
        assert!(found.contains("maybe.jl\",\"line\":2"), "{found}");
    }

    #[test]
    fn code_that_jet_only_approximates_is_reported() {
        let found = finding("UnsupportedFeature");
        assert!(found.contains("mapped.jl\",\"line\":2"), "{found}");
    }

    #[test]
    fn a_library_of_the_checked_code_leaves_no_compiled_files() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        let dir = scratch.path();
        let library = dir.join("dx-jet/rf/lib");
        fs::create_dir_all(&library).unwrap();
        fs::write(
            library.join("Helper.jl"),
            "module Helper\nhelp() = 1\nend\n",
        )
        .unwrap();
        let source = "module Source\nusing Helper: help\ntotal() = help() + missing_global\nend\n";
        let (mut command, report) = jet(dir, &["lib"], &[("source.jl", source)]);
        let out = command
            .env_remove("BAZEL_TEST")
            .env("RULES_JULIA_COMPILED_MODULES", "existing")
            .env("TEST_TMPDIR", dir)
            .run_output()
            .unwrap();
        assert_exit_code(&out, 0);
        let body = fs::read_to_string(report).unwrap();
        assert!(body.contains("\"kind\":\"UndefVarError\""), "{body}");
        let compiled = dir.join("rules_julia_depot/compiled");
        assert!(!compiled.exists(), "{}", compiled.display());
    }

    #[test]
    fn a_library_with_compiled_files_is_not_evaluated_again() {
        let scratch = dx_test_scratch::tempdir("julia-jet");
        let build = scratch.path().join("build");
        let moved = scratch.path().join("moved");
        let library = build.join("dx-jet/rf/lib");
        fs::create_dir_all(&library).unwrap();
        fs::create_dir_all(&moved).unwrap();
        fs::write(
            library.join("Helper.jl"),
            concat!(
                "module Helper\n",
                "open(io -> print(io, 'x'), ENV[\"EVALUATED\"], \"a\")\n",
                "help() = 1\n",
                "end\n"
            ),
        )
        .unwrap();
        let evaluated = scratch.path().join("evaluated");
        let source = "module Source\nusing Helper: help\ntotal() = help() + missing_global\nend\n";
        let check = |dir: &Path, compiled_modules: &str, writable: &Path| {
            let (mut command, report) = jet(dir, &["lib"], &[("source.jl", source)]);
            let config = dir.join("config.toml");
            let settings = fs::read_to_string(&config).unwrap();
            let settings = format!("precompiled = [\"rules_julia_depot\"]\n{settings}");
            fs::write(&config, settings).unwrap();
            let out = command
                .env_remove("BAZEL_TEST")
                .env("RULES_JULIA_COMPILED_MODULES", compiled_modules)
                .env("TEST_TMPDIR", writable)
                .env("EVALUATED", &evaluated)
                .run_output()
                .unwrap();
            assert_exit_code(&out, 0);
            let body = fs::read_to_string(report).unwrap();
            assert!(body.contains("\"kind\":\"UndefVarError\""), "{body}");
            fs::read_to_string(&evaluated).unwrap()
        };
        let compiled = check(&build, "yes", &build.join("dx-jet/rf"));
        dx_testing::copy_tree(&build.join("dx-jet"), &moved.join("dx-jet"));
        fs::remove_dir_all(&build).unwrap();
        let reused = check(&moved, "existing", &moved);
        assert_eq!(reused, compiled);
    }

    #[test]
    fn a_wrong_call_that_fails_inside_a_library_is_reported() {
        for call in [
            "`+(::String, ::String)`",
            "`*(::Pair{String, Int64}, ::Int64)`",
            "`*(::Nothing, ::Int64)`",
        ] {
            assert!(FINDINGS.contains(call), "{call}: {}", *FINDINGS);
        }
    }

    #[test]
    fn missing_arguments_are_a_tool_failure() {
        let bin = env_file("JULIA_JET");
        let out = Command::new(bin).run_output().unwrap();
        assert_exit_code(&out, 2);
    }
}
