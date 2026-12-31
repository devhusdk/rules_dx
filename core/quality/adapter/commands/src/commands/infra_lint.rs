use super::{
    AnsibleLintContext, EMPTY_ARGS, Invocation, OsString, Path, assemble, fixed, optional_flag,
    optional_joined, required_flag,
};

const ANSIBLE_LINT_SAFE_FIX: &str = "--fix=yaml,key-order,jinja";

const ANSIBLE_LINT_UNSAFE_FIX: &str = "--fix=all";

const BICEP_FORMAT_CHECK_ARGS: &[&str] = &["format", "--newline-kind", "LF", "--stdout"];

const BICEP_FORMAT_FIX_ARGS: &[&str] = &["format", "--newline-kind", "LF"];

const BICEP_BUILD_ARGS: &[&str] = &["build", "--no-restore", "--stdout"];

const BICEP_LINT_ARGS: &[&str] = &["lint", "--no-restore", "--diagnostics-format", "sarif"];

const END_OF_OPTIONS: &[&str] = &["--"];

const YAMLLINT_PREFIX: &[&str] = &["-f", "parsable"];

const SHELLCHECK_ARGS: &[&str] = &["--format=gcc"];

const SHELLCHECK_NORC: &[&str] = &["--norc"];

const CHECKMAKE_PREFIX: &[&str] = &["--debug", "--output", "json"];

const CHECKMAKE_TAIL: &[&str] = &["--"];

const CMAKELINT_TAIL: &[&str] = &["--"];

const REGAL_LINT_PREFIX: &[&str] = &[
    "lint",
    "--format",
    "json",
    "--no-color",
    "--fail-level",
    "warning",
];

const ACTIONLINT_TAIL: &[&str] = &["-no-color", "-format", "{{json .}}", "--"];

const ZIZMOR_PREFIX: &[&str] = &[
    "--format",
    "json",
    "--offline",
    "--no-progress",
    "--strict-collection",
    "--config",
];

const HADOLINT_TAIL: &[&str] = &["--no-color", "-f", "json", "--"];

const TRIVY_CONFIG_PREFIX: &[&str] = &[
    "config",
    "--format",
    "json",
    "--exit-code",
    "0",
    "--skip-check-update",
    "--disable-telemetry",
    "--skip-version-check",
];

const TRIVY_IMAGE_CONFIG_PREFIX: &[&str] = &[
    "image",
    "--format",
    "json",
    "--exit-code",
    "0",
    "--quiet",
    "--skip-db-update",
    "--skip-check-update",
    "--offline-scan",
    "--disable-telemetry",
    "--skip-version-check",
    "--scanners",
    "secret",
    "--image-config-scanners",
    "misconfig,secret",
    "--ignorefile",
];

const CONTAINER_STRUCTURE_TEST_PREFIX: &[&str] =
    &["test", "--driver", "tar", "--output", "json", "--no-color"];

const END_OF_FLAGS: &[&str] = &["--"];

const DEADNIX_CHECK_ARGS: &[&str] = &["--fail", "-o", "json"];

const DEADNIX_FIX_ARGS: &[&str] = &["--edit", "--"];

pub const SQLFLUFF_FORMAT_RULES: &str = "capitalisation,layout,ambiguous.union,convention.not_equal,convention.coalesce,convention.select_trailing_comma,convention.is_null,jinja.padding,structure.distinct";

pub const TRIVY_IMAGE_IGNORE_REL: &str = "dx-trivy-ignore";

pub fn ansible_lint_check(
    binary: &Path,
    files: &[&Path],
    context: &AnsibleLintContext<'_>,
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    if !context.collections.is_empty() {
        let joined = std::env::join_paths(context.collections.iter().copied())
            .unwrap_or_else(|_| OsString::new());
        argv.push(OsString::from("--dx-collections-path"));
        argv.push(joined);
    }
    argv.extend(
        ["--offline", "--nocolor", "-f", "sarif", "--project-dir"]
            .iter()
            .map(OsString::from),
    );
    argv.push(context.project_dir.as_os_str().to_owned());
    if let Some(config) = context.config {
        argv.push(OsString::from("-c"));
        argv.push(config.as_os_str().to_owned());
    }
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

pub fn ansible_lint_fix(
    binary: &Path,
    files: &[&Path],
    context: &AnsibleLintContext<'_>,
    unsafe_fixes: bool,
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    if !context.collections.is_empty() {
        let joined = std::env::join_paths(context.collections.iter().copied())
            .unwrap_or_else(|_| OsString::new());
        argv.push(OsString::from("--dx-collections-path"));
        argv.push(joined);
    }
    let fix = if unsafe_fixes {
        ANSIBLE_LINT_UNSAFE_FIX
    } else {
        ANSIBLE_LINT_SAFE_FIX
    };
    argv.extend(
        ["--offline", "--nocolor", fix, "--project-dir"]
            .iter()
            .map(OsString::from),
    );
    argv.push(context.project_dir.as_os_str().to_owned());
    if let Some(config) = context.config {
        argv.push(OsString::from("-c"));
        argv.push(config.as_os_str().to_owned());
    }
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

#[must_use]
pub fn bicep_format_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_FORMAT_CHECK_ARGS, &[file], "")
}

#[must_use]
pub fn bicep_format_fix(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_FORMAT_FIX_ARGS, &[file], "")
}

#[must_use]
pub fn bicep_build_stdout(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_BUILD_ARGS, &[file], "")
}

#[must_use]
pub fn bicep_lint_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_LINT_ARGS, &[file], "")
}

pub fn cfn_lint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(
        [
            "--format",
            "json",
            "--non-zero-exit-code",
            "informational",
            "--config-file",
        ]
        .iter()
        .map(OsString::from),
    );
    argv.push(config.as_os_str().to_owned());
    argv.push(OsString::from("--"));
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

fn sqlfluff_invocation(
    binary: &Path,
    verb: &[&str],
    files: &[&Path],
    config: &Path,
    dialect: &str,
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(verb.iter().map(OsString::from));
    argv.push(OsString::from("--config"));
    argv.push(config.as_os_str().to_owned());
    argv.push(OsString::from("--dialect"));
    argv.push(OsString::from(dialect));
    argv.extend(
        [
            "--ignore-local-config",
            "--disregard-sqlfluffignores",
            "--nocolor",
            "--disable-progress-bar",
            "--processes",
            "1",
            "--",
        ]
        .iter()
        .map(OsString::from),
    );
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

#[must_use]
pub fn sqlfluff_check(binary: &Path, files: &[&Path], config: &Path, dialect: &str) -> Invocation {
    sqlfluff_invocation(
        binary,
        &["lint", "--format", "json"],
        files,
        config,
        dialect,
    )
}

#[must_use]
pub fn sqlfluff_format_check(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    dialect: &str,
) -> Invocation {
    sqlfluff_invocation(
        binary,
        &["lint", "--format", "json", "--rules", SQLFLUFF_FORMAT_RULES],
        files,
        config,
        dialect,
    )
}

#[must_use]
pub fn sqlfluff_format_fix(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    dialect: &str,
) -> Invocation {
    sqlfluff_invocation(binary, &["format"], files, config, dialect)
}

#[must_use]
pub fn yamllint_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    match config {
        Some(_) => optional_flag(
            binary,
            YAMLLINT_PREFIX,
            "-c",
            config,
            END_OF_OPTIONS,
            files,
            "",
        ),
        None => optional_flag(
            binary,
            YAMLLINT_PREFIX,
            "-d",
            Some(Path::new("default")),
            END_OF_OPTIONS,
            files,
            "",
        ),
    }
}

#[must_use]
pub fn shellcheck_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    let suffix = if config.is_some() {
        &[][..]
    } else {
        SHELLCHECK_NORC
    };
    optional_joined(
        binary,
        SHELLCHECK_ARGS,
        "--rcfile=",
        config,
        suffix,
        files,
        "",
    )
}

#[must_use]
pub fn regal_lint(binary: &Path, args: &[String], files: &[&Path], config: &Path) -> Invocation {
    let suffix: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .chain(END_OF_FLAGS.iter().copied())
        .collect();
    required_flag(
        binary,
        REGAL_LINT_PREFIX,
        "--config-file",
        config,
        &suffix,
        files,
        "",
    )
}

#[must_use]
pub fn hlint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut flag = OsString::from("--hint=");
    flag.push(config.as_os_str());
    let head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--json"),
        flag,
        OsString::from("--"),
    ];
    assemble(binary, head, files, "")
}

#[must_use]
pub fn actionlint_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        EMPTY_ARGS,
        "-config-file",
        config,
        ACTIONLINT_TAIL,
        files,
        "",
    )
}

pub fn zizmor_check(binary: &Path, files: &[&Path], config: &Path, persona: &str) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(ZIZMOR_PREFIX.iter().map(OsString::from));
    head.push(config.as_os_str().to_owned());
    head.push(OsString::from("--persona"));
    head.push(OsString::from(persona));
    head.push(OsString::from("--"));
    assemble(binary, head, files, "")
}

#[must_use]
pub fn hadolint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        EMPTY_ARGS,
        "--config",
        Some(config),
        HADOLINT_TAIL,
        files,
        "",
    )
}

pub fn trivy_config_check(
    binary: &Path,
    file: &Path,
    cache_dir: &Path,
    severities: &[&str],
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TRIVY_CONFIG_PREFIX.iter().map(OsString::from));
    head.push(OsString::from("--severity"));
    head.push(OsString::from(severities.join(",")));
    head.push(OsString::from("--cache-dir"));
    head.push(cache_dir.as_os_str().to_owned());
    head.extend(END_OF_FLAGS.iter().map(OsString::from));
    assemble(binary, head, &[file], "")
}

pub fn trivy_image_config_check(binary: &Path, layout: &Path, cache_dir: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TRIVY_IMAGE_CONFIG_PREFIX.iter().map(OsString::from));
    head.push(OsString::from(TRIVY_IMAGE_IGNORE_REL));
    head.push(OsString::from("--cache-dir"));
    head.push(cache_dir.as_os_str().to_owned());
    head.push(OsString::from("--input"));
    head.push(layout.as_os_str().to_owned());
    Invocation {
        argv: head,
        cwd_rel: String::new(),
    }
}

pub fn container_structure_test_check(
    binary: &Path,
    archive: &Path,
    configs: &[&Path],
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(CONTAINER_STRUCTURE_TEST_PREFIX.iter().map(OsString::from));
    head.push(OsString::from("--image"));
    head.push(archive.as_os_str().to_owned());
    for config in configs {
        head.push(OsString::from("--config"));
        head.push(config.as_os_str().to_owned());
    }
    Invocation {
        argv: head,
        cwd_rel: String::new(),
    }
}

#[must_use]
pub fn checkmake_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        CHECKMAKE_PREFIX,
        "--config",
        Some(config),
        CHECKMAKE_TAIL,
        files,
        "",
    )
}

pub fn cmakelint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut flag = OsString::from("--config=");
    flag.push(config.as_os_str());
    let mut argv = vec![binary.as_os_str().to_owned(), flag];
    argv.extend(CMAKELINT_TAIL.iter().map(OsString::from));
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

pub fn deadnix_check(
    binary: &Path,
    files: &[&Path],
    lambda_arg: bool,
    lambda_pattern_names: bool,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(DEADNIX_CHECK_ARGS.iter().map(OsString::from));
    if !lambda_arg {
        head.push(OsString::from("--no-lambda-arg"));
    }
    if !lambda_pattern_names {
        head.push(OsString::from("--no-lambda-pattern-names"));
    }
    head.push(OsString::from("--"));
    assemble(binary, head, files, "")
}

#[must_use]
pub fn deadnix_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, DEADNIX_FIX_ARGS, files, "")
}
