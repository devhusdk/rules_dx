use core::ops::Range;
use core::slice;

use crate::imports::RepoImport;
use crate::text::{check_safe, line_end, line_ending, listed, opening_quote, splice, text_at};
use crate::types::{Call, ExtensionUse, ModuleError, NewTag, Str, Value};
use crate::{FLOOR_MARKER, ModuleFile};

impl ModuleFile {
    fn cut(&self, spans: &[Range<usize>]) -> Result<String, ModuleError> {
        let mut sorted = spans.to_vec();
        sorted.sort_by_key(|span| span.start);
        let mut runs: Vec<Range<usize>> = Vec::new();
        for span in sorted {
            if let Some(run) = runs.last_mut()
                && matches!(text_at(&self.source, run.end..span.start)?.trim(), "" | ",")
            {
                run.end = run.end.max(span.end);
            } else {
                runs.push(span);
            }
        }
        let ranges = runs
            .iter()
            .map(|span| self.erase(span))
            .collect::<Result<Vec<_>, _>>()?;
        let mut text = String::with_capacity(self.source.len());
        let mut at = 0;
        for range in ranges {
            if range.start > at {
                text.push_str(text_at(&self.source, at..range.start)?);
            }
            at = at.max(range.end);
        }
        text.push_str(text_at(&self.source, at..)?);
        Ok(text)
    }

    fn erase(&self, span: &Range<usize>) -> Result<Range<usize>, ModuleError> {
        let before = text_at(&self.source, ..span.start)?;
        let rest = text_at(&self.source, span.end..)?;
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        let line_end = rest.find('\n').map_or(rest.len(), |at| at + 1);
        let lead = text_at(before, line_start..)?;
        let tail = text_at(rest, ..line_end)?;
        if lead.trim().is_empty() && matches!(tail.trim(), "" | ",") {
            return Ok(line_start..span.end + line_end);
        }
        if let Some(after) = rest.trim_start().strip_prefix(',') {
            return Ok(span.start..self.source.len() - after.trim_start_matches(' ').len());
        }
        let start = before
            .trim_end()
            .strip_suffix(',')
            .map_or(span.start, str::len);
        Ok(start..span.end)
    }

    #[inline]
    pub fn floor_comment(&self, name: &str) -> Result<Option<String>, ModuleError> {
        let call = self.bazel_dep(name)?;
        let (_, lines) = self.floor_lines(call)?;
        if lines.is_empty() {
            return Ok(None);
        }
        let reasons: Vec<&str> = lines
            .iter()
            .map(|line| {
                line.trim_start()
                    .strip_prefix(FLOOR_MARKER)
                    .unwrap_or_default()
                    .trim()
            })
            .collect();
        Ok(Some(reasons.join(" ")))
    }

    fn floor_lines(&self, call: &Call) -> Result<(usize, Vec<&str>), ModuleError> {
        let line_start = text_at(&self.source, ..call.span.start)?
            .rfind('\n')
            .map_or(0, |at| at + 1);
        if !text_at(&self.source, line_start..call.span.start)?
            .trim()
            .is_empty()
        {
            return Err(ModuleError::NoInsertPoint {
                reason: format!(
                    "bazel_dep at line {} does not start its own line",
                    call.line
                ),
            });
        }
        let mut start = line_start;
        let mut lines = Vec::new();
        while start > 0 {
            let prev_end = start - 1;
            let prev_start = text_at(&self.source, ..prev_end)?
                .rfind('\n')
                .map_or(0, |at| at + 1);
            let line = text_at(&self.source, prev_start..prev_end)?.trim_end_matches('\r');
            if !line.trim_start().starts_with(FLOOR_MARKER) {
                break;
            }
            lines.push(line);
            start = prev_start;
        }
        lines.reverse();
        Ok((start, lines))
    }

    #[inline]
    pub fn insert_bazel_dep(&self, name: &str, version: &str) -> Result<String, ModuleError> {
        for value in [name, version] {
            check_safe(value)?;
        }
        match self.bazel_dep(name) {
            Ok(_) | Err(ModuleError::Ambiguous { .. }) => {
                return Err(ModuleError::AlreadyDeclared {
                    name: name.to_owned(),
                });
            }
            Err(ModuleError::NotFound { name: _name }) => {}
            Err(other) => return Err(other),
        }
        let eol = line_ending(&self.source);
        let line = format!("bazel_dep(name = \"{name}\", version = \"{version}\")");
        let anchor = self
            .calls_named("bazel_dep")
            .last()
            .map(|call| (call.span.end, false))
            .or_else(|| {
                self.calls_named("module")
                    .last()
                    .map(|call| (call.span.end, true))
            });
        let out = if let Some((end, after_module)) = anchor {
            let at = line_end(&self.source, end);
            let mut text = String::new();
            if at == self.source.len() && !self.source.ends_with('\n') {
                text.push_str(eol);
            }
            if after_module {
                text.push_str(eol);
            }
            text.push_str(&line);
            text.push_str(eol);
            splice(&self.source, at, &text)?
        } else {
            let mut text = String::new();
            if !self.source.is_empty() && !self.source.ends_with('\n') {
                text.push_str(eol);
            }
            if !self.source.trim().is_empty() {
                text.push_str(eol);
            }
            text.push_str(&line);
            text.push_str(eol);
            splice(&self.source, self.source.len(), &text)?
        };
        let reparsed = Self::parse(&out)?;
        if reparsed
            .bazel_dep_version(name)
            .map(|value_value| value_value.value.as_str())
            != Ok(version)
        {
            return Err(ModuleError::NoInsertPoint {
                reason: "insert did not round-trip".to_owned(),
            });
        }
        Ok(out)
    }

    #[inline]
    pub fn move_bazel_dep_above(
        &self,
        name: &str,
        other: &str,
    ) -> Result<Option<String>, ModuleError> {
        let (moved, anchor) = match (self.bazel_dep(name), self.bazel_dep(other)) {
            (Ok(moved), Ok(anchor)) if anchor.span.start < moved.span.start => (moved, anchor),
            (Err(ModuleError::NotFound { .. }) | Ok(_), Ok(_))
            | (_, Err(ModuleError::NotFound { .. })) => return Ok(None),
            (Err(error), _) | (_, Err(error)) => return Err(error),
        };
        let start_of = |at: usize| {
            text_at(&self.source, ..at).map(|head| head.rfind('\n').map_or(0, |index| index + 1))
        };
        let from = start_of(moved.span.start)?;
        let to = start_of(anchor.span.start)?;
        let end = line_end(&self.source, moved.span.end);
        let mut block = text_at(&self.source, from..end)?.to_owned();
        if !block.ends_with('\n') {
            block.push_str(line_ending(&self.source));
        }
        let mut out = text_at(&self.source, ..to)?.to_owned();
        out.push_str(&block);
        out.push_str(text_at(&self.source, to..from)?);
        out.push_str(text_at(&self.source, end..)?);
        Self::parse(&out).map(|_| Some(out))
    }

    #[inline]
    pub fn insert_extension_block(
        &self,
        extension: ExtensionUse<'_>,
        tags: &[NewTag],
        repos: &[RepoImport],
    ) -> Result<String, ModuleError> {
        let ExtensionUse {
            binding,
            bzl,
            isolate,
            name: ext,
        } = extension;
        for value in [binding, bzl, ext].into_iter().chain(
            repos
                .iter()
                .flat_map(|import| [import.alias.as_str(), import.repo.as_str()]),
        ) {
            check_safe(value)?;
        }
        for tag in tags {
            tag.check()?;
        }
        let bound = self
            .extension_bindings(bzl, ext)
            .iter()
            .any(|entry| entry.0 == binding && self.is_isolated(binding, entry.1) == isolate);
        if !bound
            && self
                .calls_named("use_extension")
                .any(|call| call.binding.as_deref() == Some(binding))
        {
            return Err(ModuleError::NoInsertPoint {
                reason: format!("{binding} is already bound to another extension"),
            });
        }
        let imported = self.repo_imports(binding);
        let missing: Vec<&RepoImport> = repos
            .iter()
            .filter(|import| !imported.iter().any(|entry| entry.repo == import.repo))
            .collect();
        if let Some(import) = missing
            .iter()
            .find(|import| self.defines_repo(&import.alias))
        {
            return Err(ModuleError::NoInsertPoint {
                reason: format!("{} already names another repository", import.alias),
            });
        }
        let eol = line_ending(&self.source);
        let mut text = String::new();
        if !self.source.is_empty() && !self.source.ends_with('\n') {
            text.push_str(eol);
        }
        if !self.source.trim().is_empty() {
            text.push_str(eol);
        }
        let mut lines = Vec::new();
        if !bound {
            let isolate = if isolate { ", isolate = True" } else { "" };
            lines.push(format!(
                "{binding} = use_extension(\"{bzl}\", \"{ext}\"{isolate})"
            ));
        }
        lines.extend(tags.iter().map(|tag| tag.render(binding)));
        if !missing.is_empty() {
            let (renamed, kept): (Vec<&RepoImport>, Vec<&RepoImport>) = missing
                .into_iter()
                .partition(|import| import.alias != import.repo);
            let imports: Vec<String> = kept
                .into_iter()
                .chain(renamed)
                .map(RepoImport::render)
                .collect();
            lines.push(format!("use_repo({binding}, {})", imports.join(", ")));
        }
        for line in lines {
            for part in line.split('\n') {
                text.push_str(part);
                text.push_str(eol);
            }
        }
        let out = splice(&self.source, self.source.len(), &text)?;
        let reparsed = Self::parse(&out)?;
        let tag_name = |tag: &NewTag| format!("{binding}.{}", tag.name);
        let count = |file: &Self, name: &str| file.calls_named(name).count();
        let round_trips = tags.iter().all(|tag| {
            let name = tag_name(tag);
            count(&reparsed, &name) > count(self, &name)
        });
        if !round_trips {
            return Err(ModuleError::NoInsertPoint {
                reason: "insert did not round-trip".to_owned(),
            });
        }
        Ok(out)
    }

    #[inline]
    pub fn replace(&self, literal: &Str, value: &str) -> Result<String, ModuleError> {
        if literal.value == value {
            return Ok(self.source.clone());
        }
        if value
            .chars()
            .any(|ch| ch == '"' || ch == '\'' || ch == '\\' || ch.is_control())
        {
            return Err(ModuleError::UnsafeString {
                value: value.to_owned(),
            });
        }
        let token = text_at(&self.source, literal.span.clone())?;
        let open = token.find(['"', '\'']).unwrap_or(0);
        let (prefix, body) = token.split_at_checked(open).unwrap_or(("", token));
        let quote = opening_quote(body).unwrap_or_default();
        let mut out = String::with_capacity(self.source.len() + value.len());
        out.push_str(text_at(&self.source, ..literal.span.start)?);
        out.push_str(prefix);
        out.push_str(quote);
        out.push_str(value);
        out.push_str(quote);
        out.push_str(text_at(&self.source, literal.span.end..)?);
        Ok(out)
    }

    #[inline]
    pub fn set_bazel_dep_version(&self, name: &str, version: &str) -> Result<String, ModuleError> {
        let literal = self.bazel_dep_version(name)?;
        self.replace(literal, version)
    }

    #[inline]
    pub fn set_override_version(&self, name: &str, version: &str) -> Result<String, ModuleError> {
        let literal = self.override_version(name)?;
        self.replace(literal, version)
    }

    #[inline]
    pub fn without_override_patch(&self, name: &str, label: &str) -> Result<String, ModuleError> {
        let call = self.single_version_override(name)?;
        let items = call
            .arg("patches")
            .and_then(Value::as_list)
            .unwrap_or_default();
        let item = listed(items, label).ok_or_else(|| ModuleError::ItemNotListed {
            call: format!("single_version_override {name:?} patches"),
            item: label.to_owned(),
        })?;
        if items.len() > 1 {
            return self.cut(slice::from_ref(&item.span));
        }
        let spans: Vec<Range<usize>> = call
            .named
            .iter()
            .zip(&call.named_spans)
            .filter(|&(entry, _)| entry.0 == "patches" || entry.0 == "patch_strip")
            .map(|(_, span)| span.clone())
            .collect();
        self.cut(&spans)
    }
}
