use super::{Invocation, OsString, Path, assemble, fixed, invocation, optional_flag};
use quality_exec_schema::file_url;

const BUILDIFIER_CHECK_ARGS: &[&str] = &["--mode=check", "--format=json", "--lint=warn"];

const BUILDIFIER_FIX_ARGS: &[&str] = &["--mode=fix", "--lint=fix"];

const BUILDIFIER_BARE_FLAG: &str = "--config=off";

const RUSTFMT_PREFIX: &str = "--edition";

const RUSTFMT_MIDDLE: &[&str] = &[
    "--color=never",
    "--config",
    "skip_children=true",
    "--config-path",
];

const RUSTFMT_CHECK_FLAG: &str = "--check";

const TAPLO_LINT_BASE: &[&str] = &["lint", "--colors=never", "--no-auto-config"];

const TAPLO_FORMAT_BASE: &[&str] = &["format", "--colors=never", "--no-auto-config"];

const TAPLO_FORMAT_CHECK_FLAG: &[&str] = &["--check"];

const TAPLO_CONFIG_FLAG: &str = "-c";

const TAPLO_SCHEMA_FLAG: &str = "--schema";

const TOMBI_REPORT_ARGS: &[&str] = &[
    "--offline",
    "--diagnostics-format",
    "json",
    "--diagnostics-file",
];

const TOMBI_FIX_ARGS: &[&str] = &["format", "--offline"];

const VALE_FIXED: &[&str] = &["--output=JSON", "--no-color", "--no-global", "--no-wrap"];

const LYCHEE_FIXED: &[&str] = &[
    "--offline",
    "--format",
    "json",
    "--no-progress",
    "--include-fragments",
    "--no-ignore",
    "--exclude",
    "[$]FLUTTER_BASE_HREF$",
];

const LYCHEE_PROTOCOL_RELATIVE_OFFLINE: &[&str] = &["--exclude", "^file://[^/]"];

const LYCHEE_PROTOCOL_RELATIVE_ONLINE: &[&str] = &["--remap", "^file://([^/].*) https://$1"];

const TAPLO_LINT_SCHEMA_REL: &str = "dx-taplo-lint/schema.json";

pub(super) fn buildifier(
    binary: &Path,
    mode_args: &[&str],
    files: &[&Path],
    config_dir_rel: Option<&str>,
) -> Invocation {
    config_dir_rel.map_or_else(
        || {
            let mut args = mode_args.to_vec();
            args.push(BUILDIFIER_BARE_FLAG);
            invocation(binary, &args, files, "")
        },
        |dir| invocation(binary, mode_args, files, dir),
    )
}

#[must_use]
pub fn buildifier_check(
    binary: &Path,
    files: &[&Path],
    config_dir_rel: Option<&str>,
) -> Invocation {
    buildifier(binary, BUILDIFIER_CHECK_ARGS, files, config_dir_rel)
}

#[must_use]
pub fn buildifier_fix(binary: &Path, files: &[&Path], config_dir_rel: Option<&str>) -> Invocation {
    buildifier(binary, BUILDIFIER_FIX_ARGS, files, config_dir_rel)
}

pub fn rustfmt(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    edition: &str,
    check: bool,
) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from(RUSTFMT_PREFIX),
        OsString::from(edition),
    ];
    head.extend(RUSTFMT_MIDDLE.iter().map(OsString::from));
    head.push(config.as_os_str().to_owned());
    if check {
        head.push(OsString::from(RUSTFMT_CHECK_FLAG));
    }
    assemble(binary, head, files, "")
}

#[must_use]
pub fn taplo_lint(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    scratch_root: &Path,
    cwd_rel: &str,
) -> Invocation {
    let schema = format!(
        "{}/{TAPLO_LINT_SCHEMA_REL}",
        file_url(&scratch_root.to_string_lossy())
    );
    optional_flag(
        binary,
        TAPLO_LINT_BASE,
        TAPLO_CONFIG_FLAG,
        config,
        &[TAPLO_SCHEMA_FLAG, &schema],
        files,
        cwd_rel,
    )
}

pub fn taplo_format(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    check: bool,
    cwd_rel: &str,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TAPLO_FORMAT_BASE.iter().map(OsString::from));
    if check {
        head.extend(TAPLO_FORMAT_CHECK_FLAG.iter().map(OsString::from));
    }
    if let Some(path) = config {
        head.push(OsString::from(TAPLO_CONFIG_FLAG));
        head.push(path.as_os_str().to_owned());
    }
    assemble(binary, head, files, cwd_rel)
}

#[must_use]
pub fn tombi_lint(
    binary: &Path,
    files: &[&Path],
    report: &Path,
    config_dir_rel: &str,
) -> Invocation {
    tombi_report(binary, &["lint"], files, report, config_dir_rel)
}

#[must_use]
pub fn tombi_format_check(
    binary: &Path,
    files: &[&Path],
    report: &Path,
    config_dir_rel: &str,
) -> Invocation {
    tombi_report(
        binary,
        &["format", "--check"],
        files,
        report,
        config_dir_rel,
    )
}

fn tombi_report(
    binary: &Path,
    command: &[&str],
    files: &[&Path],
    report: &Path,
    config_dir_rel: &str,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(command.iter().map(OsString::from));
    head.extend(TOMBI_REPORT_ARGS.iter().map(OsString::from));
    head.push(report.as_os_str().to_owned());
    assemble(binary, head, files, config_dir_rel)
}

#[must_use]
pub fn tombi_fix(binary: &Path, files: &[&Path], config_dir_rel: &str) -> Invocation {
    fixed(binary, TOMBI_FIX_ARGS, files, config_dir_rel)
}

pub fn vale_check(binary: &Path, ini: &Path, files: &[&Path], ini_dir_rel: &str) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--config"),
        ini.as_os_str().to_owned(),
    ];
    head.extend(VALE_FIXED.iter().map(OsString::from));
    assemble(binary, head, files, ini_dir_rel)
}

#[derive(Debug, Clone, Copy)]
pub enum LycheeFiles<'files> {
    Listed { fallback: bool, list: &'files Path },
    Named(&'files [&'files Path]),
}

const SPHINX_PAGES: &str = r"^file://.*\.(md|markdown|rst|html|png|jpg|jpeg|gif|svg|webp|pdf|py|txt|toml|yaml|yml|json)(#.*)?$";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteBuilder {
    Javadoc,
    Sphinx,
}

impl SiteBuilder {
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "javadoc" => Some(Self::Javadoc),
            "sphinx" => Some(Self::Sphinx),
            _ => None,
        }
    }

    const fn flags(self) -> &'static [&'static str] {
        match self {
            Self::Javadoc => &["--exclude", r"^file://.*\.html(#.*)?$"],
            Self::Sphinx => &["--exclude", "^file://", "--include", SPHINX_PAGES],
        }
    }
}

pub fn lychee_check(
    binary: &Path,
    files: &LycheeFiles<'_>,
    root: Option<&Path>,
    online: bool,
    config: Option<&Path>,
    builder: Option<SiteBuilder>,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    if let Some(path) = config {
        head.push(OsString::from("--config"));
        head.push(path.as_os_str().to_owned());
    }
    head.extend(
        LYCHEE_FIXED
            .iter()
            .filter(|flag| !online || **flag != "--offline")
            .map(OsString::from),
    );
    let protocol_relative = if online {
        LYCHEE_PROTOCOL_RELATIVE_ONLINE
    } else {
        LYCHEE_PROTOCOL_RELATIVE_OFFLINE
    };
    head.extend(protocol_relative.iter().map(OsString::from));
    if online {
        for scheme in ["http", "https"] {
            head.push(OsString::from("--scheme"));
            head.push(OsString::from(scheme));
        }
    }
    if let Some(root) = root {
        head.push(OsString::from("--root-dir"));
        head.push(root.as_os_str().to_owned());
    }
    head.extend(
        builder
            .map_or(&[][..], SiteBuilder::flags)
            .iter()
            .map(OsString::from),
    );
    let named = match *files {
        LycheeFiles::Named(named) => named,
        LycheeFiles::Listed { fallback, list } => {
            if fallback {
                head.push(OsString::from("--fallback-extensions"));
                head.push(OsString::from("rst,rest,adoc,asciidoc,asc"));
            }
            head.push(OsString::from("--files-from"));
            head.push(list.as_os_str().to_owned());
            &[]
        }
    };
    assemble(binary, head, named, "")
}
