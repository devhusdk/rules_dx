use super::check_runs::CHECK_ONLY;
use super::fixtures::{scratch_path, slashed};
use super::shard::{Shard, exit, wrote};
use super::tool_case::ToolCase;
use quality_exec::schema::SCRATCH;
use quality_result::proto::Severity::{Error, Warning};

const TYPECHECK: Shard = Shard {
    capability: "typecheck",
    ..CHECK_ONLY.shard
};

const PHPCS: ToolCase = ToolCase {
    args: &[
        "--report=json",
        "-q",
        "--no-colors",
        "--no-cache",
        "--basepath=",
        "--standard=PSR12",
        "--",
        "${files}",
    ],
    clean: exit(
        0,
        r#"{"totals":{"errors":0,"warnings":0,"fixable":0},"files":{}}"#,
        "",
    ),
    dirty: exit(
        1,
        r#"{"totals":{"errors":1,"warnings":0,"fixable":1},"files":{"${scratch_json}/lib/bad.php":{"errors":1,"warnings":0,"messages":[{"message":"Header blocks must be separated by a single blank line","source":"PSR12.Files.FileHeader.SpacingAfterTagBlock","severity":5,"fixable":true,"type":"ERROR","line":2,"column":1}]}}}"#,
        "",
    ),
    found: &[(
        "lib/bad.php",
        "phpcs/PSR12.Files.FileHeader.SpacingAfterTagBlock",
        Warning,
        "Header blocks must be separated by a single blank line",
    )],
    shard: Shard {
        class: "php",
        files: &[("lib/bad.php", "<?php\n$x = 1;\n")],
        id: "phpcs",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const LUALS: ToolCase = ToolCase {
    args: &[
        "--check=${scratch}",
        "--quiet",
        "--checklevel=Warning",
        "--check_format=json",
        "--check_out_path=${scratch}/.dx-luals/check.json",
        "--logpath=${scratch}/.dx-luals/log",
        "--metapath=${scratch}/.dx-luals/meta",
        "--configpath=${scratch}/.dx-luals/luarc.json",
    ],
    clean: wrote(0, "[]"),
    dirty: wrote(
        0,
        r#"{"${scratch_url}/lib/bad.lua":[{"code":"param-type-mismatch","message":"Cannot assign","range":{"start":{"line":2,"character":4}},"severity":2}],"${scratch_url}/dx-luals/mod/dep.lua":[{"code":"x","message":"dep","range":{"start":{"line":0,"character":0}},"severity":2}]}"#,
    ),
    failures: &[(exit(1, "", "boom"), "boom")],
    found: &[(
        "lib/bad.lua",
        "luals/param-type-mismatch",
        Error,
        "Cannot assign",
    )],
    shard: Shard {
        class: "lua",
        config: Some(("cfg/luarc.json", "{}")),
        files: &[("lib/bad.lua", "local x = 1\nlocal y = 2\nf('a')\n")],
        id: "luals",
        tool_files: &[("dx-luals/mod/dep.lua", "return {}\n")],
        ..TYPECHECK
    },
    ..CHECK_ONLY
};

const JET: ToolCase = ToolCase {
    args: &[
        "--config",
        "${scratch}/dx-jet/config.toml",
        "--scratch",
        "${scratch}",
        "--report",
        "${scratch}/.dx-jet/report.json",
    ],
    dirty: wrote(
        0,
        concat!(
            r#"{"v":1,"kind":"UndefVarError","message":"x is not defined","frames":[{"file":"${scratch_json}/lib/bad.jl","line":3}]}"#,
            "\n",
            r#"{"v":1,"kind":"MethodError","message":"dep","frames":[{"file":"${scratch_json}/dx-jet/rf/_main/dep.jl","line":1}]}"#,
            "\n"
        ),
    ),
    env: &[("RULES_JULIA_COMPILED_MODULES", "existing")],
    failures: &[(exit(2, "", "boom"), "exited 2")],
    found: &[("lib/bad.jl", "jet/UndefVarError", Error, "x is not defined")],
    shard: Shard {
        class: "julia",
        files: &[("lib/bad.jl", "f() = x\n\n\n")],
        id: "jet",
        tool_files: &[
            (
                "dx-jet/config.toml",
                "includes = []\nroots = [\"lib/bad.jl\"]\n",
            ),
            ("dx-jet/rf/_main/dep.jl", "x = 1\n"),
        ],
        ..TYPECHECK
    },
    ..CHECK_ONLY
};

const SORBET: ToolCase = ToolCase {
    args: &[
        "--no-config",
        "--color=never",
        "--no-error-sections",
        "--silence-dev-message",
        "--max-threads=1",
        "--",
        "${files}",
        "${scratch}/dx-sorbet/dep/lib/dep.rb",
    ],
    clean: exit(0, "", "No errors! Great job.\n"),
    dirty: exit(
        100,
        "",
        "${scratch}/lib/bad.rb:3: Method `g` does not exist on `A` https://srb.help/7003\n     3 |A.new.g\n\n${scratch}/dx-sorbet/dep/lib/dep.rb:1: dep https://srb.help/5002\n     1 |x\n\nErrors: 2\n",
    ),
    failures: &[(exit(100, "", "boom"), "boom")],
    found: &[(
        "lib/bad.rb",
        "sorbet/7003",
        Error,
        "Method `g` does not exist on `A`",
    )],
    shard: Shard {
        class: "ruby",
        files: &[("lib/bad.rb", "# typed: true\nA.new\nA.new.g\n")],
        id: "sorbet",
        tool_files: &[("dx-sorbet/dep/lib/dep.rb", "X = 1\n")],
        ..TYPECHECK
    },
    ..CHECK_ONLY
};

const PHPSTAN: ToolCase = ToolCase {
    args: &[
        "analyse",
        "--no-progress",
        "--no-interaction",
        "--error-format=json",
        "-c",
        "${scratch}/.dx-phpstan/dx.neon",
        "--",
        "${files}",
    ],
    clean: exit(
        0,
        r#"{"totals":{"errors":0,"file_errors":0},"files":[],"errors":[]}"#,
        "",
    ),
    dirty: exit(
        1,
        r#"{"totals":{"errors":0,"file_errors":2},"files":{"${scratch_json}/lib/bad.php":{"errors":1,"messages":[{"message":"Method f() should return int.","line":3,"ignorable":true,"identifier":"return.type"}]},"/elsewhere/dep.php":{"errors":1,"messages":[{"message":"x","line":1,"ignorable":true}]}},"errors":[]}"#,
        "",
    ),
    found: &[(
        "lib/bad.php",
        "phpstan/return.type",
        Error,
        "Method f() should return int.",
    )],
    shard: Shard {
        class: "php",
        files: &[("lib/bad.php", "<?php\nfunction f(): int { return 'a'; }\n")],
        id: "phpstan",
        tool_files: &[
            ("dx-phpstan/scan/lib/Dep.php", "<?php\n"),
            ("dx-phpstan/pkg/vendor/x/X.php", "<?php\n"),
        ],
        ..TYPECHECK
    },
    ..CHECK_ONLY
};

pub(super) const REPORTER_CASES: &[ToolCase] = &[PHPCS, LUALS, JET, SORBET, PHPSTAN];

#[test]
fn a_made_config_names_the_dependencies_and_the_limits_of_the_run() {
    for (case, wanted) in [
        (LUALS, &["\"Lua 5.4\"", "${scratch_json}/dx-luals/mod"][..]),
        (
            PHPSTAN,
            &[
                "maximumNumberOfProcesses: 1",
                "tmpDir",
                "dx-phpstan/scan",
                "dx-phpstan/pkg",
                "level: 5",
            ],
        ),
    ] {
        let planned = case.shard.planned();
        let [(_, text)] = planned.check().make_files.as_slice() else {
            panic!("{}: one config", case.shard.id);
        };
        let text = slashed(&text.replace("\\\\", "\\"));
        for part in wanted {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
}

#[test]
fn phpstan_writes_its_config_and_its_cache_in_the_scratch() {
    let planned = PHPSTAN.shard.planned();
    let check = planned.check();
    let [(path, text)] = check.make_files.as_slice() else {
        panic!("{:?}", check.make_files);
    };
    let cache = scratch_path(SCRATCH, ".dx-phpstan/tmp");
    assert_eq!(*path, scratch_path(SCRATCH, ".dx-phpstan/dx.neon"));
    assert!(text.contains(&format!("tmpDir: '{cache}'")), "{text}");
    assert!(check.make_dirs.contains(&cache), "{:?}", check.make_dirs);
}
