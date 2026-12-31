use super::{BIN, FILE, argv_strings};
use crate::commands::{
    Invocation, LycheeFiles, RuffConfig, ScalafixContext, biome_format_check, biome_format_fix,
    biome_lint_check, biome_lint_fix, buildifier_check, buildifier_fix, clang_format_check,
    clang_format_fix, csharpier_check, csharpier_fix, detekt_check, eslint_check, eslint_fix,
    fantomas_check, fantomas_fix, fsharplint_check, gofumpt_check, gofumpt_fix,
    google_java_format_check, google_java_format_fix, ktfmt_check, ktfmt_fix, listed_files_check,
    lychee_check, perltidy_check, perltidy_fix, pmd_check, prettier_check, prettier_fix,
    pydoclint_check, remark_check, remark_fix, ruff_check, ruff_fix, ruff_format_check,
    ruff_format_fix, rustfmt, scalafix_check, scalafix_fix, scalafmt_check, scalafmt_fix,
    spotbugs_check, taplo_format, taplo_lint, tombi_fix, tombi_format_check, tombi_lint, ty_check,
    vale_check, weeder_check,
};
use crate::launch::{LaunchError, ResolvedTool};
use std::path::Path;

fn cases() -> Vec<(&'static str, Invocation)> {
    let bin = Path::new(BIN);
    let file = Path::new(FILE);
    let py = Path::new("/scratch/a.py");
    let js = Path::new("/scratch/src/a.js");
    let skipped = ["--skip=lint/style".to_owned()];
    let biome_config = Path::new("/scratch/cfg");
    let eslint = ResolvedTool::direct("eslint", bin);
    let eslint_config = Path::new("/scratch/cfg/eslint.config.js");
    let prettier = ResolvedTool::direct("prettier", bin);
    let prettierrc = Path::new("/scratch/cfg/.prettierrc.json");
    let remark = ResolvedTool::direct("remark", bin);
    let mdx = Path::new("/scratch/docs/a.mdx");
    let tombi_report = Path::new("/s/dx-tombi/report.json");
    let scala = Path::new("/scratch/Sample.scala");
    let jars = [Path::new("/scratch/own.jar"), Path::new("/scratch/dep.jar")];
    let scala_version = ["--scala-version".to_owned(), "3.3.9".to_owned()];
    let scalafix = ScalafixContext {
        args: &scala_version,
        config: Path::new("/scratch/.scalafix.conf"),
        sourceroot: Path::new("/scratch"),
        classpath: &jars,
    };
    let cs = Path::new("/scratch/Sample.cs");
    let fs = Path::new("/scratch/Sample.fs");
    let java = Path::new("/scratch/src/Hello.java");
    let kt = Path::new("/scratch/src/Hello.kt");
    let c = Path::new("/scratch/Sample.c");
    let go = Path::new("/scratch/Sample.go");
    let pm = Path::new("/scratch/sample.pm");
    let perltidyrc = Some(Path::new("/scratch/.perltidyrc"));
    let rustfmt_toml = Path::new("/scratch/r.toml");
    let taplo_toml = Some(Path::new("/s/t.toml"));
    let ruff_toml = RuffConfig::File(Path::new("/s/r.toml"));
    vec![
        (
            "buildifier check with a config dir",
            buildifier_check(bin, &[file], Some("tools/build")),
        ),
        (
            "buildifier check without a config",
            buildifier_check(bin, &[file], None),
        ),
        (
            "buildifier fix with a root config",
            buildifier_fix(bin, &[file], Some("")),
        ),
        (
            "buildifier fix without a config",
            buildifier_fix(bin, &[file], None),
        ),
        (
            "rustfmt check 2021",
            rustfmt(bin, &[file], rustfmt_toml, "2021", true),
        ),
        (
            "rustfmt check 2018",
            rustfmt(bin, &[file], rustfmt_toml, "2018", true),
        ),
        (
            "rustfmt fix",
            rustfmt(bin, &[file], rustfmt_toml, "2021", false),
        ),
        (
            "taplo lint",
            taplo_lint(bin, &[file], None, Path::new("/s"), ""),
        ),
        (
            "taplo lint configured",
            taplo_lint(bin, &[file], taplo_toml, Path::new("/s"), "cfg"),
        ),
        (
            "taplo format check",
            taplo_format(bin, &[file], None, true, ""),
        ),
        (
            "taplo format fix",
            taplo_format(bin, &[file], None, false, ""),
        ),
        (
            "taplo format check configured",
            taplo_format(bin, &[file], taplo_toml, true, "cfg"),
        ),
        ("tombi lint", tombi_lint(bin, &[file], tombi_report, "cfg")),
        (
            "tombi format check",
            tombi_format_check(bin, &[file], tombi_report, "cfg"),
        ),
        ("tombi fix", tombi_fix(bin, &[file], "cfg")),
        (
            "listed files check",
            listed_files_check(
                bin,
                Path::new("/scratch"),
                Path::new("/scratch/files.json"),
                &["--kind", "heading-hierarchy"],
            ),
        ),
        (
            "vale check",
            vale_check(bin, Path::new("/scratch/v/.vale.ini"), &[file], "v"),
        ),
        (
            "lychee offline",
            lychee_check(
                bin,
                &LycheeFiles::Named(&[file]),
                Some(Path::new("/scratch")),
                false,
                None,
                None,
            ),
        ),
        (
            "lychee online",
            lychee_check(
                bin,
                &LycheeFiles::Named(&[file]),
                Some(Path::new("/scratch")),
                true,
                None,
                None,
            ),
        ),
        (
            "lychee with a config and no root",
            lychee_check(
                bin,
                &LycheeFiles::Named(&[file]),
                None,
                false,
                Some(Path::new("/scratch/lychee.toml")),
                None,
            ),
        ),
        (
            "lychee with a list",
            lychee_check(
                bin,
                &LycheeFiles::Listed {
                    fallback: true,
                    list: Path::new("/scratch/list.txt"),
                },
                None,
                false,
                None,
                None,
            ),
        ),
        ("perltidy check", perltidy_check(bin, pm, perltidyrc)),
        ("perltidy fix", perltidy_fix(bin, &[pm], perltidyrc)),
        (
            "ruff check",
            ruff_check(bin, &[py], RuffConfig::Isolated, None, ""),
        ),
        (
            "ruff check with a dir list",
            ruff_check(
                bin,
                &[Path::new("/scratch/a/x.py")],
                RuffConfig::Isolated,
                Some("${dirs}"),
                "",
            ),
        ),
        (
            "ruff check configured",
            ruff_check(
                bin,
                &[py],
                RuffConfig::File(Path::new("/scratch/r.toml")),
                None,
                "services/api",
            ),
        ),
        (
            "ruff check with the nearest config",
            ruff_check(bin, &[py], RuffConfig::Nearest, Some("${dirs}"), ""),
        ),
        (
            "ruff fix",
            ruff_fix(bin, &[py], RuffConfig::Isolated, None, "a", false),
        ),
        (
            "ruff unsafe fix",
            ruff_fix(bin, &[py], RuffConfig::Isolated, None, "a", true),
        ),
        (
            "ruff format check",
            ruff_format_check(bin, &[py], RuffConfig::Isolated, None, "b"),
        ),
        (
            "ruff format fix configured",
            ruff_format_fix(bin, &[py], ruff_toml, None, "c"),
        ),
        (
            "ruff format fix configured with a dir list",
            ruff_format_fix(
                bin,
                &[Path::new("/scratch/a/x.py")],
                ruff_toml,
                Some("${dirs}"),
                "",
            ),
        ),
        ("ty check", ty_check(bin, &[py], &[], None)),
        (
            "ty check with a search path",
            ty_check(bin, &[py], &[Path::new("/scratch/pkg")], None),
        ),
        (
            "ty check configured",
            ty_check(bin, &[py], &[], Some(Path::new("/s/ty.toml"))),
        ),
        ("pydoclint", pydoclint_check(bin, &[py], None)),
        (
            "pydoclint configured",
            pydoclint_check(bin, &[py], Some(Path::new("/scratch/p.toml"))),
        ),
        (
            "weeder",
            weeder_check(
                bin,
                Path::new("/scratch/weeder.toml"),
                Path::new("/scratch/hie"),
            ),
        ),
        (
            "biome lint check",
            biome_lint_check(bin, &[js], biome_config, &[]),
        ),
        (
            "biome lint check with arguments",
            biome_lint_check(bin, &[js], biome_config, &skipped),
        ),
        (
            "biome lint fix",
            biome_lint_fix(bin, &[js], biome_config, &[], false),
        ),
        (
            "biome lint fix with arguments",
            biome_lint_fix(bin, &[js], biome_config, &skipped, false),
        ),
        (
            "biome lint unsafe fix",
            biome_lint_fix(bin, &[js], biome_config, &[], true),
        ),
        (
            "biome format check",
            biome_format_check(bin, &[js], biome_config),
        ),
        (
            "biome format fix",
            biome_format_fix(bin, &[js], biome_config),
        ),
        (
            "eslint check",
            eslint_check(&eslint, &[js], Some(eslint_config)).expect("eslint check"),
        ),
        (
            "eslint check nearest",
            eslint_check(&eslint, &[js], None).expect("eslint check nearest"),
        ),
        (
            "eslint fix",
            eslint_fix(&eslint, &[js], Some(eslint_config)).expect("eslint fix"),
        ),
        (
            "prettier check",
            prettier_check(&prettier, &[js], None).expect("prettier check"),
        ),
        (
            "prettier fix",
            prettier_fix(&prettier, &[js], None).expect("prettier fix"),
        ),
        (
            "prettier check configured",
            prettier_check(&prettier, &[js], Some(prettierrc)).expect("prettier check"),
        ),
        (
            "prettier fix configured",
            prettier_fix(&prettier, &[js], Some(prettierrc)).expect("prettier fix"),
        ),
        (
            "remark check",
            remark_check(&remark, &[mdx], None).expect("remark check"),
        ),
        (
            "remark fix with settings",
            remark_fix(&remark, &[mdx], Some(Path::new("/scratch/remark.json")))
                .expect("remark fix"),
        ),
        ("scalafmt check", scalafmt_check(bin, &[scala], None)),
        (
            "scalafmt check configured",
            scalafmt_check(bin, &[scala], Some(Path::new("/scratch/.scalafmt.conf"))),
        ),
        ("scalafmt fix", scalafmt_fix(bin, &[scala], None)),
        (
            "scalafix check",
            scalafix_check(bin, &[scala], &scalafix).expect("scalafix check"),
        ),
        (
            "scalafix fix",
            scalafix_fix(bin, &[scala], &scalafix).expect("scalafix fix"),
        ),
        ("csharpier check", csharpier_check(bin, &[cs], None)),
        (
            "csharpier check configured",
            csharpier_check(bin, &[cs], Some(Path::new("/scratch/.csharpierrc"))),
        ),
        ("csharpier fix", csharpier_fix(bin, &[cs], None)),
        (
            "csharpier fix configured",
            csharpier_fix(bin, &[cs], Some(Path::new("/scratch/.csharpierrc"))),
        ),
        ("fantomas check", fantomas_check(bin, &[fs])),
        ("fantomas fix", fantomas_fix(bin, &[fs])),
        (
            "fsharplint",
            fsharplint_check(
                bin,
                &[fs],
                Path::new("/scratch/context.json"),
                Some(Path::new("/scratch/fsharplint.json")),
            ),
        ),
        (
            "google-java-format check",
            google_java_format_check(bin, &[java]),
        ),
        (
            "google-java-format fix",
            google_java_format_fix(bin, &[java]),
        ),
        ("ktfmt check", ktfmt_check(bin, &[kt])),
        ("ktfmt fix", ktfmt_fix(bin, &[kt])),
        (
            "pmd",
            pmd_check(bin, &[java], Path::new("/scratch/pmd.xml")),
        ),
        (
            "spotbugs",
            spotbugs_check(bin, &[java], &[], "default", None).expect("spotbugs"),
        ),
        (
            "spotbugs at max effort with a filter",
            spotbugs_check(
                bin,
                &[java],
                &[],
                "max",
                Some(Path::new("/scratch/filter.xml")),
            )
            .expect("spotbugs"),
        ),
        (
            "spotbugs with an aux classpath",
            spotbugs_check(
                bin,
                &[java],
                &[Path::new("/scratch/a.jar"), Path::new("/scratch/b.jar")],
                "default",
                None,
            )
            .expect("spotbugs"),
        ),
        (
            "detekt",
            detekt_check(
                bin,
                &[Path::new("/scratch/A.kt"), Path::new("/scratch/B.kt")],
                Path::new("/scratch/dx-detekt-default/detekt.yml"),
                None,
                Path::new("/scratch/.dx-detekt/report.xml"),
                &[],
            )
            .expect("detekt"),
        ),
        (
            "detekt with a baseline",
            detekt_check(
                bin,
                &[Path::new("/scratch/A.kt")],
                Path::new("/scratch/detekt.yml"),
                Some(Path::new("/scratch/detekt-baseline.xml")),
                Path::new("/scratch/.dx-detekt/report.xml"),
                &[Path::new("/scratch/dx-detekt/aux/0-a.jar")],
            )
            .expect("detekt"),
        ),
        ("clang-format check", clang_format_check(bin, &[c], None)),
        (
            "clang-format check configured",
            clang_format_check(bin, &[c], Some(Path::new("/scratch/.clang-format"))),
        ),
        ("clang-format fix", clang_format_fix(bin, &[c], None)),
        ("gofumpt check", gofumpt_check(bin, &[go], "go1.26")),
        ("gofumpt fix", gofumpt_fix(bin, &[go], "go1.26")),
    ]
}

#[test]
fn each_language_tool_runs_its_exact_argv_from_its_config_dir() {
    let owned: Vec<(&str, Vec<String>, String)> = cases()
        .into_iter()
        .map(|(name, invocation)| (name, argv_strings(&invocation), invocation.cwd_rel))
        .collect();
    let actual: Vec<(&str, Vec<&str>, &str)> = owned
        .iter()
        .map(|(name, argv, cwd)| {
            (
                *name,
                argv.iter().map(String::as_str).collect(),
                cwd.as_str(),
            )
        })
        .collect();
    let classpath = path_arg(["/scratch/own.jar", "/scratch/dep.jar"]);
    let aux_classpath = path_arg(["/scratch/a.jar", "/scratch/b.jar"]);
    let expected: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "buildifier check with a config dir",
            vec![BIN, "--mode=check", "--format=json", "--lint=warn", FILE],
            "tools/build",
        ),
        (
            "buildifier check without a config",
            vec![
                BIN,
                "--mode=check",
                "--format=json",
                "--lint=warn",
                "--config=off",
                FILE,
            ],
            "",
        ),
        (
            "buildifier fix with a root config",
            vec![BIN, "--mode=fix", "--lint=fix", FILE],
            "",
        ),
        (
            "buildifier fix without a config",
            vec![BIN, "--mode=fix", "--lint=fix", "--config=off", FILE],
            "",
        ),
        (
            "rustfmt check 2021",
            vec![
                BIN,
                "--edition",
                "2021",
                "--color=never",
                "--config",
                "skip_children=true",
                "--config-path",
                "/scratch/r.toml",
                "--check",
                FILE,
            ],
            "",
        ),
        (
            "rustfmt check 2018",
            vec![
                BIN,
                "--edition",
                "2018",
                "--color=never",
                "--config",
                "skip_children=true",
                "--config-path",
                "/scratch/r.toml",
                "--check",
                FILE,
            ],
            "",
        ),
        (
            "rustfmt fix",
            vec![
                BIN,
                "--edition",
                "2021",
                "--color=never",
                "--config",
                "skip_children=true",
                "--config-path",
                "/scratch/r.toml",
                FILE,
            ],
            "",
        ),
        (
            "taplo lint",
            vec![
                BIN,
                "lint",
                "--colors=never",
                "--no-auto-config",
                "--schema",
                "file:///s/dx-taplo-lint/schema.json",
                FILE,
            ],
            "",
        ),
        (
            "taplo lint configured",
            vec![
                BIN,
                "lint",
                "--colors=never",
                "--no-auto-config",
                "-c",
                "/s/t.toml",
                "--schema",
                "file:///s/dx-taplo-lint/schema.json",
                FILE,
            ],
            "cfg",
        ),
        (
            "taplo format check",
            vec![
                BIN,
                "format",
                "--colors=never",
                "--no-auto-config",
                "--check",
                FILE,
            ],
            "",
        ),
        (
            "taplo format fix",
            vec![BIN, "format", "--colors=never", "--no-auto-config", FILE],
            "",
        ),
        (
            "taplo format check configured",
            vec![
                BIN,
                "format",
                "--colors=never",
                "--no-auto-config",
                "--check",
                "-c",
                "/s/t.toml",
                FILE,
            ],
            "cfg",
        ),
        (
            "tombi lint",
            vec![
                BIN,
                "lint",
                "--offline",
                "--diagnostics-format",
                "json",
                "--diagnostics-file",
                "/s/dx-tombi/report.json",
                FILE,
            ],
            "cfg",
        ),
        (
            "tombi format check",
            vec![
                BIN,
                "format",
                "--check",
                "--offline",
                "--diagnostics-format",
                "json",
                "--diagnostics-file",
                "/s/dx-tombi/report.json",
                FILE,
            ],
            "cfg",
        ),
        ("tombi fix", vec![BIN, "format", "--offline", FILE], "cfg"),
        (
            "listed files check",
            vec![
                BIN,
                "--root",
                "/scratch",
                "--files",
                "/scratch/files.json",
                "--kind",
                "heading-hierarchy",
            ],
            "",
        ),
        (
            "vale check",
            vec![
                BIN,
                "--config",
                "/scratch/v/.vale.ini",
                "--output=JSON",
                "--no-color",
                "--no-global",
                "--no-wrap",
                FILE,
            ],
            "v",
        ),
        (
            "lychee offline",
            vec![
                BIN,
                "--offline",
                "--format",
                "json",
                "--no-progress",
                "--include-fragments",
                "--no-ignore",
                "--exclude",
                "[$]FLUTTER_BASE_HREF$",
                "--exclude",
                "^file://[^/]",
                "--root-dir",
                "/scratch",
                FILE,
            ],
            "",
        ),
        (
            "lychee online",
            vec![
                BIN,
                "--format",
                "json",
                "--no-progress",
                "--include-fragments",
                "--no-ignore",
                "--exclude",
                "[$]FLUTTER_BASE_HREF$",
                "--remap",
                "^file://([^/].*) https://$1",
                "--scheme",
                "http",
                "--scheme",
                "https",
                "--root-dir",
                "/scratch",
                FILE,
            ],
            "",
        ),
        (
            "lychee with a config and no root",
            vec![
                BIN,
                "--config",
                "/scratch/lychee.toml",
                "--offline",
                "--format",
                "json",
                "--no-progress",
                "--include-fragments",
                "--no-ignore",
                "--exclude",
                "[$]FLUTTER_BASE_HREF$",
                "--exclude",
                "^file://[^/]",
                FILE,
            ],
            "",
        ),
        (
            "lychee with a list",
            vec![
                BIN,
                "--offline",
                "--format",
                "json",
                "--no-progress",
                "--include-fragments",
                "--no-ignore",
                "--exclude",
                "[$]FLUTTER_BASE_HREF$",
                "--exclude",
                "^file://[^/]",
                "--fallback-extensions",
                "rst,rest,adoc,asciidoc,asc",
                "--files-from",
                "/scratch/list.txt",
            ],
            "",
        ),
        (
            "perltidy check",
            vec![
                BIN,
                "--profile=/scratch/.perltidyrc",
                "--standard-output",
                "--standard-error-output",
                "--output-line-ending=unix",
                "/scratch/sample.pm",
            ],
            "",
        ),
        (
            "perltidy fix",
            vec![
                BIN,
                "--profile=/scratch/.perltidyrc",
                "-nst",
                "-b",
                "-bext=/",
                "--standard-error-output",
                "--output-line-ending=unix",
                "/scratch/sample.pm",
            ],
            "",
        ),
        (
            "ruff check",
            vec![
                BIN,
                "check",
                "--isolated",
                "--config",
                "src = ['/scratch']",
                "--no-cache",
                "--no-respect-gitignore",
                "--ignore",
                "EXE001,EXE002",
                "--output-format",
                "json",
                "/scratch/a.py",
            ],
            "",
        ),
        (
            "ruff check with a dir list",
            vec![
                BIN,
                "check",
                "--isolated",
                "--config",
                "src = [${dirs}]",
                "--no-cache",
                "--no-respect-gitignore",
                "--ignore",
                "EXE001,EXE002",
                "--output-format",
                "json",
                "/scratch/a/x.py",
            ],
            "",
        ),
        (
            "ruff check configured",
            vec![
                BIN,
                "check",
                "--config",
                "/scratch/r.toml",
                "--no-cache",
                "--no-respect-gitignore",
                "--ignore",
                "EXE001,EXE002",
                "--output-format",
                "json",
                "/scratch/a.py",
            ],
            "services/api",
        ),
        (
            "ruff check with the nearest config",
            vec![
                BIN,
                "check",
                "--no-cache",
                "--no-respect-gitignore",
                "--ignore",
                "EXE001,EXE002",
                "--output-format",
                "json",
                "/scratch/a.py",
            ],
            "",
        ),
        (
            "ruff fix",
            vec![
                BIN,
                "check",
                "--isolated",
                "--config",
                "src = ['/scratch']",
                "--no-cache",
                "--no-respect-gitignore",
                "--ignore",
                "EXE001,EXE002",
                "--fix",
                "/scratch/a.py",
            ],
            "a",
        ),
        (
            "ruff unsafe fix",
            vec![
                BIN,
                "check",
                "--isolated",
                "--config",
                "src = ['/scratch']",
                "--no-cache",
                "--no-respect-gitignore",
                "--ignore",
                "EXE001,EXE002",
                "--fix",
                "--unsafe-fixes",
                "/scratch/a.py",
            ],
            "a",
        ),
        (
            "ruff format check",
            vec![
                BIN,
                "format",
                "--isolated",
                "--config",
                "src = ['/scratch']",
                "--no-cache",
                "--no-respect-gitignore",
                "--check",
                "--output-format",
                "json",
                "/scratch/a.py",
            ],
            "b",
        ),
        (
            "ruff format fix configured",
            vec![
                BIN,
                "format",
                "--config",
                "/s/r.toml",
                "--no-cache",
                "--no-respect-gitignore",
                "/scratch/a.py",
            ],
            "c",
        ),
        (
            "ruff format fix configured with a dir list",
            vec![
                BIN,
                "format",
                "--config",
                "/s/r.toml",
                "--no-cache",
                "--no-respect-gitignore",
                "/scratch/a/x.py",
            ],
            "",
        ),
        (
            "ty check",
            vec![
                BIN,
                "check",
                "--output-format",
                "concise",
                "--no-progress",
                "--no-respect-ignore-files",
                "/scratch/a.py",
            ],
            "",
        ),
        (
            "ty check with a search path",
            vec![
                BIN,
                "check",
                "--output-format",
                "concise",
                "--no-progress",
                "--no-respect-ignore-files",
                "--extra-search-path",
                "/scratch/pkg",
                "/scratch/a.py",
            ],
            "",
        ),
        (
            "ty check configured",
            vec![
                BIN,
                "check",
                "--output-format",
                "concise",
                "--no-progress",
                "--no-respect-ignore-files",
                "--config-file",
                "/s/ty.toml",
                "/scratch/a.py",
            ],
            "",
        ),
        ("pydoclint", vec![BIN, "--quiet", "/scratch/a.py"], ""),
        (
            "pydoclint configured",
            vec![
                BIN,
                "--quiet",
                "--config",
                "/scratch/p.toml",
                "/scratch/a.py",
            ],
            "",
        ),
        (
            "weeder",
            vec![
                BIN,
                "--config",
                "/scratch/weeder.toml",
                "--hie-directory",
                "/scratch/hie",
            ],
            "",
        ),
        (
            "biome lint check",
            vec![
                BIN,
                "lint",
                "--reporter=json",
                "--colors=off",
                "--no-errors-on-unmatched",
                "--config-path",
                "/scratch/cfg",
                "--error-on-warnings",
                "--vcs-enabled=false",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "biome lint check with arguments",
            vec![
                BIN,
                "lint",
                "--reporter=json",
                "--colors=off",
                "--no-errors-on-unmatched",
                "--config-path",
                "/scratch/cfg",
                "--error-on-warnings",
                "--vcs-enabled=false",
                "--skip=lint/style",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "biome lint fix",
            vec![
                BIN,
                "lint",
                "--reporter=json",
                "--colors=off",
                "--no-errors-on-unmatched",
                "--config-path",
                "/scratch/cfg",
                "--write",
                "--vcs-enabled=false",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "biome lint fix with arguments",
            vec![
                BIN,
                "lint",
                "--reporter=json",
                "--colors=off",
                "--no-errors-on-unmatched",
                "--config-path",
                "/scratch/cfg",
                "--write",
                "--vcs-enabled=false",
                "--skip=lint/style",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "biome lint unsafe fix",
            vec![
                BIN,
                "lint",
                "--reporter=json",
                "--colors=off",
                "--no-errors-on-unmatched",
                "--config-path",
                "/scratch/cfg",
                "--write",
                "--vcs-enabled=false",
                "--unsafe",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "biome format check",
            vec![
                BIN,
                "format",
                "--reporter=json",
                "--colors=off",
                "--no-errors-on-unmatched",
                "--config-path",
                "/scratch/cfg",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "biome format fix",
            vec![
                BIN,
                "format",
                "--reporter=json",
                "--colors=off",
                "--no-errors-on-unmatched",
                "--config-path",
                "/scratch/cfg",
                "--write",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "eslint check",
            vec![
                BIN,
                "-c",
                "/scratch/cfg/eslint.config.js",
                "-f",
                "json",
                "--pass-on-unpruned-suppressions",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "eslint check nearest",
            vec![
                BIN,
                "-f",
                "json",
                "--pass-on-unpruned-suppressions",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "eslint fix",
            vec![
                BIN,
                "-c",
                "/scratch/cfg/eslint.config.js",
                "-f",
                "json",
                "--pass-on-unpruned-suppressions",
                "--fix",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "prettier check",
            vec![BIN, "--no-editorconfig", "--check", "/scratch/src/a.js"],
            "",
        ),
        (
            "prettier fix",
            vec![BIN, "--no-editorconfig", "--write", "/scratch/src/a.js"],
            "",
        ),
        (
            "prettier check configured",
            vec![
                BIN,
                "--dx-config=/scratch/cfg/.prettierrc.json",
                "--no-editorconfig",
                "--check",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "prettier fix configured",
            vec![
                BIN,
                "--dx-config=/scratch/cfg/.prettierrc.json",
                "--no-editorconfig",
                "--write",
                "/scratch/src/a.js",
            ],
            "",
        ),
        (
            "remark check",
            vec![BIN, "--check", "/scratch/docs/a.mdx"],
            "",
        ),
        (
            "remark fix with settings",
            vec![
                BIN,
                "--settings",
                "/scratch/remark.json",
                "--write",
                "/scratch/docs/a.mdx",
            ],
            "",
        ),
        (
            "scalafmt check",
            vec![BIN, "--list", "/scratch/Sample.scala"],
            "",
        ),
        (
            "scalafmt check configured",
            vec![
                BIN,
                "--list",
                "--config",
                "/scratch/.scalafmt.conf",
                "/scratch/Sample.scala",
            ],
            "",
        ),
        ("scalafmt fix", vec![BIN, "/scratch/Sample.scala"], ""),
        (
            "scalafix check",
            vec![
                BIN,
                "--check",
                "--no-stale-semanticdb",
                "--config",
                "/scratch/.scalafix.conf",
                "--sourceroot",
                "/scratch",
                "--classpath",
                classpath.as_str(),
                "--scala-version",
                "3.3.9",
                "/scratch/Sample.scala",
            ],
            "",
        ),
        (
            "scalafix fix",
            vec![
                BIN,
                "--config",
                "/scratch/.scalafix.conf",
                "--sourceroot",
                "/scratch",
                "--classpath",
                classpath.as_str(),
                "--scala-version",
                "3.3.9",
                "/scratch/Sample.scala",
            ],
            "",
        ),
        (
            "csharpier check",
            vec![BIN, "check", "/scratch/Sample.cs"],
            "",
        ),
        (
            "csharpier check configured",
            vec![
                BIN,
                "check",
                "--config-path",
                "/scratch/.csharpierrc",
                "/scratch/Sample.cs",
            ],
            "",
        ),
        (
            "csharpier fix",
            vec![BIN, "format", "--no-cache", "/scratch/Sample.cs"],
            "",
        ),
        (
            "csharpier fix configured",
            vec![
                BIN,
                "format",
                "--no-cache",
                "--config-path",
                "/scratch/.csharpierrc",
                "/scratch/Sample.cs",
            ],
            "",
        ),
        (
            "fantomas check",
            vec![BIN, "check", "--json", "/scratch/Sample.fs"],
            "",
        ),
        ("fantomas fix", vec![BIN, "/scratch/Sample.fs"], ""),
        (
            "fsharplint",
            vec![
                BIN,
                "--context",
                "/scratch/context.json",
                "--config",
                "/scratch/fsharplint.json",
                "/scratch/Sample.fs",
            ],
            "",
        ),
        (
            "google-java-format check",
            vec![
                BIN,
                "--dry-run",
                "--set-exit-if-changed",
                "/scratch/src/Hello.java",
            ],
            "",
        ),
        (
            "google-java-format fix",
            vec![BIN, "--replace", "/scratch/src/Hello.java"],
            "",
        ),
        (
            "ktfmt check",
            vec![
                BIN,
                "--kotlinlang-style",
                "--dry-run",
                "--set-exit-if-changed",
                "/scratch/src/Hello.kt",
            ],
            "",
        ),
        (
            "ktfmt fix",
            vec![BIN, "--kotlinlang-style", "/scratch/src/Hello.kt"],
            "",
        ),
        (
            "pmd",
            vec![
                BIN,
                "check",
                "--dir",
                "/scratch/src/Hello.java",
                "--format",
                "sarif",
                "--threads",
                "0",
                "--rulesets",
                "/scratch/pmd.xml",
            ],
            "",
        ),
        (
            "spotbugs",
            vec![
                BIN,
                "-textui",
                "-effort:default",
                "-sarif",
                "/scratch/src/Hello.java",
            ],
            "",
        ),
        (
            "spotbugs at max effort with a filter",
            vec![
                BIN,
                "-textui",
                "-effort:max",
                "-low",
                "-exclude",
                "/scratch/filter.xml",
                "-sarif",
                "/scratch/src/Hello.java",
            ],
            "",
        ),
        (
            "spotbugs with an aux classpath",
            vec![
                BIN,
                "-textui",
                "-effort:default",
                "-sarif",
                "-auxclasspath",
                aux_classpath.as_str(),
                "/scratch/src/Hello.java",
            ],
            "",
        ),
        (
            "detekt",
            vec![
                BIN,
                "--config",
                "/scratch/dx-detekt-default/detekt.yml",
                "--report",
                "xml:/scratch/.dx-detekt/report.xml",
                "--input",
                "/scratch/A.kt,/scratch/B.kt",
            ],
            "",
        ),
        (
            "detekt with a baseline",
            vec![
                BIN,
                "--config",
                "/scratch/detekt.yml",
                "--baseline",
                "/scratch/detekt-baseline.xml",
                "--classpath",
                "/scratch/dx-detekt/aux/0-a.jar",
                "--report",
                "xml:/scratch/.dx-detekt/report.xml",
                "--input",
                "/scratch/A.kt",
            ],
            "",
        ),
        (
            "clang-format check",
            vec![BIN, "--dry-run", "--Werror", "/scratch/Sample.c"],
            "",
        ),
        (
            "clang-format check configured",
            vec![
                BIN,
                "--dry-run",
                "--Werror",
                "--style=file:/scratch/.clang-format",
                "/scratch/Sample.c",
            ],
            "",
        ),
        ("clang-format fix", vec![BIN, "-i", "/scratch/Sample.c"], ""),
        (
            "gofumpt check",
            vec![BIN, "-lang=go1.26", "-d", "/scratch/Sample.go"],
            "",
        ),
        (
            "gofumpt fix",
            vec![BIN, "-lang=go1.26", "-w", "/scratch/Sample.go"],
            "",
        ),
    ];
    assert_eq!(actual, expected);
}

fn path_arg<const N: usize>(paths: [&str; N]) -> String {
    dx_testing::path_value(paths)
        .into_string()
        .expect("utf8 path list")
}

#[test]
fn js_tools_without_a_program_fail_before_any_spawn() {
    let tool = |name: &str| ResolvedTool::direct(name, Path::new(""));
    let missing = |name: &str| LaunchError::MissingProgram {
        tool: name.to_owned(),
    };
    assert_eq!(
        [
            eslint_check(
                &tool("eslint"),
                &[],
                Some(Path::new("/scratch/cfg/eslint.config.js"))
            ),
            remark_check(&tool("remark"), &[Path::new("/scratch/docs/a.mdx")], None),
        ],
        [Err(missing("eslint")), Err(missing("remark"))]
    );
}
