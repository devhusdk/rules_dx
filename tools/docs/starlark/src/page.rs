use crate::markdown::{cell, code, first_sentence, lead, link_text};
use crate::module::{Kind, Param, Symbol, Tag};
use crate::upstream::{Forwarded, Origin};
use crate::{Group, Sources};
use alloc::collections::BTreeSet;
use alloc::fmt::Write as _;
use core::iter;

const BAZEL_ATTRIBUTES: &str = "https://bazel.build/reference/be/common-definitions";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Section {
    Libraries,
    Binaries,
    Tests,
    Benchmarks,
    Deployments,
    ApiDocs,
    Other,
    Setup,
    RepositoryRules,
    Providers,
    Functions,
}

impl Section {
    pub(crate) fn of(symbol: &Symbol) -> Self {
        match symbol.kind {
            Kind::Extension => return Self::Setup,
            Kind::Function => return Self::Functions,
            Kind::Provider => return Self::Providers,
            Kind::RepositoryRule => return Self::RepositoryRules,
            Kind::Macro | Kind::Rule => {}
        }
        let suffixes: [(&[&str], Self); 6] = [
            (
                &["_library", "_library_group", "_proc_macro"],
                Self::Libraries,
            ),
            (&["_binary", "_app", "_application"], Self::Binaries),
            (&["_test"], Self::Tests),
            (&["_bench"], Self::Benchmarks),
            (&["_deploy", "deployment"], Self::Deployments),
            (&["_doc_shard", "docs_site"], Self::ApiDocs),
        ];
        suffixes
            .into_iter()
            .find(|(names, _)| names.iter().any(|suffix| symbol.name.ends_with(suffix)))
            .map_or(Self::Other, |(_, section)| section)
    }

    const fn title(self) -> &'static str {
        match self {
            Self::Libraries => "Libraries",
            Self::Binaries => "Binaries",
            Self::Tests => "Tests",
            Self::Benchmarks => "Benchmarks",
            Self::Deployments => "Deployments",
            Self::ApiDocs => "API docs",
            Self::Other => "Other rules",
            Self::Setup => "Set up in MODULE.bazel",
            Self::RepositoryRules => "Repository rules",
            Self::Providers => "Providers",
            Self::Functions => "Functions",
        }
    }

    const fn short_title(self) -> &'static str {
        match self {
            Self::Setup => "Setup",
            _ => self.title(),
        }
    }

    const fn anchor(self) -> &'static str {
        match self {
            Self::Libraries => "libraries",
            Self::Binaries => "binaries",
            Self::Tests => "tests",
            Self::Benchmarks => "benchmarks",
            Self::Deployments => "deployments",
            Self::ApiDocs => "api-docs",
            Self::Other => "other-rules",
            Self::Setup => "setup",
            Self::RepositoryRules => "repository-rules",
            Self::Providers => "providers",
            Self::Functions => "functions",
        }
    }

    const fn column(self) -> &'static str {
        match self {
            Self::Setup => "Extension",
            Self::Providers => "Provider",
            Self::Functions => "Function",
            _ => "Rule",
        }
    }
}

fn sections<'group>(group: &'group Group<'_>) -> Vec<(Section, Vec<&'group Symbol>)> {
    let mut found: Vec<(Section, Vec<&Symbol>)> = Vec::new();
    for symbol in &group.symbols {
        let section = Section::of(symbol);
        match found.last_mut() {
            Some((last, members)) if *last == section => members.push(symbol),
            _ => found.push((section, vec![symbol])),
        }
    }
    found
}

pub(crate) fn overview(groups: &[Group<'_>]) -> String {
    let mut text = "# API reference\n\n\
        Look up every rule, module extension and provider you can load from `rules_dx`. \
        Pick your language, or go straight to the kind of rule you need.\n\n\
        [Common attributes](api/common-attributes.md) explains the attributes that most rules share, such as `srcs` and `deps`.\n"
        .to_owned();
    for (heading, guided) in [("Languages", true), ("For every language", false)] {
        let rows: Vec<&Group<'_>> = groups
            .iter()
            .filter(|group| group.guide == guided)
            .collect();
        if rows.is_empty() {
            continue;
        }
        let column = if guided { "Language" } else { "Area" };
        write!(
            text,
            "\n## {heading}\n\n| {column} | What you can use |\n| --- | --- |\n"
        )
        .unwrap_or_default();
        for group in rows {
            let route = format!("api/{}.md", group.id);
            let kinds: Vec<String> = sections(group)
                .iter()
                .map(|(section, _)| {
                    format!("[{}]({route}#{})", section.short_title(), section.anchor())
                })
                .collect();
            writeln!(
                text,
                "| [{}]({route}) | {} |",
                cell(&link_text(group.title)),
                kinds.join(" · ")
            )
            .unwrap_or_default();
        }
    }
    text
}

pub(crate) fn group_page(group: &Group<'_>) -> String {
    let mut text = format!(
        "# {} rules\n\nEverything you can load from `@rules_dx//{}`.",
        link_text(group.title),
        group.id
    );
    if group.guide {
        write!(
            text,
            " New here? Start with the [{} guide](../docs/languages/{}.md).",
            link_text(group.title),
            group.id
        )
        .unwrap_or_default();
    }
    text.push('\n');
    let found = sections(group);
    push_group_load(&mut text, &found);
    for (section, symbols) in &found {
        write!(
            text,
            "\n## {} {{#{}}}\n\n",
            section.title(),
            section.anchor()
        )
        .unwrap_or_default();
        let (described, bare): (Vec<_>, Vec<_>) = symbols
            .iter()
            .map(|symbol| {
                let link = format!("[{}]({}/{}.md)", code(&symbol.name), group.id, symbol.name);
                let (summary, _) = lead(&symbol.doc);
                (link, first_sentence(&summary).to_owned())
            })
            .partition(|(_, summary)| !summary.is_empty());
        if !described.is_empty() {
            write!(
                text,
                "| {} | What it does |\n| --- | --- |\n",
                section.column()
            )
            .unwrap_or_default();
            for (link, summary) in &described {
                writeln!(text, "| {link} | {} |", cell(summary)).unwrap_or_default();
            }
        }
        if !described.is_empty() && !bare.is_empty() {
            text.push('\n');
        }
        for (link, _) in &bare {
            writeln!(text, "- {link}").unwrap_or_default();
        }
    }
    text
}

fn push_group_load(text: &mut String, found: &[(Section, Vec<&Symbol>)]) {
    let firsts: Vec<&Symbol> = found
        .iter()
        .filter(|(section, _)| *section < Section::Setup)
        .filter_map(|(_, symbols)| symbols.first().copied())
        .take(3)
        .collect();
    let Some(file) = firsts.first().map(|symbol| symbol.file.as_str()) else {
        return;
    };
    let mut names: Vec<String> = firsts
        .iter()
        .filter(|symbol| symbol.file == file)
        .map(|symbol| format!("\"{}\"", symbol.name))
        .collect();
    names.sort();
    write!(
        text,
        "\n```python\nload(\"{file}\", {})\n```\n",
        names.join(", ")
    )
    .unwrap_or_default();
}

pub(crate) fn symbol_page(group: &Group<'_>, symbol: &Symbol, sources: &Sources<'_>) -> String {
    let mut text = format!("# {}\n\n", link_text(&symbol.name));
    let (summary, details) = lead(&symbol.doc);
    if !summary.is_empty() {
        write!(text, "{summary}\n\n").unwrap_or_default();
    }
    write!(
        text,
        "[{} rules](../{}.md)",
        link_text(group.title),
        group.id
    )
    .unwrap_or_default();
    if group.guide {
        write!(text, " · [Guide](../../docs/languages/{}.md)", group.id).unwrap_or_default();
    }
    if let Some(source) = &symbol.source {
        write!(text, " · [Source]({}{source})", sources.url).unwrap_or_default();
    }
    write!(text, "\n\n```python\n{}\n```\n", usage(symbol)).unwrap_or_default();
    if !details.is_empty() {
        write!(text, "\n{details}\n").unwrap_or_default();
    }
    let heading = match symbol.kind {
        Kind::Function => "Arguments",
        Kind::Provider => "Fields",
        _ => "Attributes",
    };
    if !symbol.params.is_empty() {
        write!(text, "\n## {heading}\n").unwrap_or_default();
        push_params(
            &mut text,
            &Table {
                common: if symbol.makes_targets() {
                    sources.common
                } else {
                    &[]
                },
                has_default: symbol.kind != Kind::Provider,
                params: &symbol.params,
                scope: "",
            },
        );
    }
    if let Some(forwarded) = &symbol.forwarded {
        push_forwarded(&mut text, symbol, forwarded, sources.common);
    } else if let Some(rest) = &symbol.rest {
        write!(
            text,
            "\n{} passes other keyword arguments (`**{rest}`) on to the rule it wraps. \
             This page does not list the attributes of that rule. \
             [Common attributes](../common-attributes.md) explains the ones most rules share.\n",
            code(&symbol.name)
        )
        .unwrap_or_default();
    }
    for tag in &symbol.tags {
        push_tag(&mut text, symbol, tag);
    }
    text
}

fn push_forwarded(text: &mut String, symbol: &Symbol, forwarded: &Forwarded, common: &[String]) {
    let repositories: BTreeSet<&str> = forwarded.origins.iter().map(Origin::repository).collect();
    let repositories: Vec<String> = repositories.into_iter().map(link_text).collect();
    let rules: Vec<String> = forwarded
        .origins
        .iter()
        .map(|origin| format!("{} in {}", code(&origin.name), code(&origin.load)))
        .collect();
    write!(
        text,
        "\n## Attributes from {} {{#upstream-attributes}}\n\n\
         {} passes these on to {}. \
         It also takes the [attributes that every Bazel rule has]({BAZEL_ATTRIBUTES}).\n",
        repositories.join(" and "),
        code(&symbol.name),
        rules.join(" or ")
    )
    .unwrap_or_default();
    push_params(
        text,
        &Table {
            common,
            has_default: true,
            params: &forwarded.params,
            scope: "",
        },
    );
}

fn push_tag(text: &mut String, symbol: &Symbol, tag: &Tag) {
    write!(
        text,
        "\n## {} {{#tag-{}}}\n",
        code(&format!("{}.{}", symbol.name, tag.name)),
        tag.name
    )
    .unwrap_or_default();
    let (summary, details) = lead(&tag.doc);
    if !summary.is_empty() {
        write!(text, "\n{summary}\n").unwrap_or_default();
    }
    if !details.is_empty() {
        write!(text, "\n{details}\n").unwrap_or_default();
    }
    push_params(
        text,
        &Table {
            common: &[],
            has_default: true,
            params: &tag.params,
            scope: &format!("{}.", tag.name),
        },
    );
}

fn usage(symbol: &Symbol) -> String {
    let Symbol { file, name, .. } = symbol;
    match symbol.kind {
        Kind::Extension => return format!("{name} = use_extension(\"{file}\", \"{name}\")"),
        Kind::Provider => return format!("load(\"{file}\", \"{name}\")"),
        Kind::RepositoryRule => {
            return format!("{name} = use_repo_rule(\"{file}\", \"{name}\")");
        }
        Kind::Function | Kind::Macro | Kind::Rule => {}
    }
    let arguments = symbol
        .params
        .iter()
        .map(|param| {
            if param.required || param.default.is_empty() {
                param.name.clone()
            } else {
                format!("{} = {}", param.name, param.default)
            }
        })
        .chain(symbol.rest.iter().map(|rest| format!("**{rest}")));
    let lines: Vec<String> = iter::once(format!("load(\"{file}\", \"{name}\")\n\n{name}("))
        .chain(arguments.map(|argument| format!("    {argument},")))
        .chain(iter::once(")".to_owned()))
        .collect();
    lines.join("\n")
}

struct Table<'table> {
    common: &'table [String],
    has_default: bool,
    params: &'table [Param],
    scope: &'table str,
}

fn push_params(text: &mut String, table: &Table<'_>) {
    let mut described = Vec::new();
    let mut bare = Vec::new();
    let mut details = Vec::new();
    for param in table.params {
        let (mut summary, more) = lead(&param.doc);
        let id = format!("{}{}", table.scope, param.name);
        if !more.is_empty() {
            let separator = if summary.is_empty() { "" } else { " " };
            write!(summary, "{separator}[More](#{id}-details)").unwrap_or_default();
            details.push(format!(
                "\n### {} {{#{id}-details}}\n\n{more}\n",
                code(&param.name)
            ));
        }
        if !param.values.is_empty() {
            let separator = if summary.is_empty() { "" } else { " " };
            let values: Vec<String> = param.values.iter().map(|value| code(value)).collect();
            write!(summary, "{separator}Allowed values: {}.", values.join(", "))
                .unwrap_or_default();
        }
        let mut row = cells(table, param, &id);
        if summary.is_empty() {
            bare.push(row);
        } else {
            row.push(cell(&summary));
            described.push(row);
        }
    }
    let mut header = vec!["Name"];
    if table.params.iter().any(|param| param.kind.is_some()) {
        header.push("Type");
    }
    if table.has_default {
        header.push("Default");
    }
    let mut described_header = header.clone();
    described_header.push("Description");
    push_rows(text, &described_header, &described);
    push_rows(text, &header, &bare);
    for detail in details {
        text.push_str(&detail);
    }
}

fn cells(table: &Table<'_>, param: &Param, id: &str) -> Vec<String> {
    let name = code(&param.name);
    let shown = if table.common.contains(&param.name) {
        format!("[{name}](../common-attributes.md#{})", param.name)
    } else {
        name
    };
    let mut cells = vec![format!("<a id=\"{id}\"></a>{shown}")];
    cells.extend(param.kind.map(str::to_owned));
    if table.has_default {
        cells.push(if param.required {
            "required".to_owned()
        } else if param.default.is_empty() {
            "optional".to_owned()
        } else {
            cell(&code(&param.default))
        });
    }
    cells
}

fn push_rows(text: &mut String, header: &[&str], rows: &[Vec<String>]) {
    if rows.is_empty() {
        return;
    }
    let rule = vec!["---"; header.len()];
    write!(
        text,
        "\n| {} |\n| {} |\n",
        header.join(" | "),
        rule.join(" | ")
    )
    .unwrap_or_default();
    for row in rows {
        writeln!(text, "| {} |", row.join(" | ")).unwrap_or_default();
    }
}
