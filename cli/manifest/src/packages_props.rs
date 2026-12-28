use crate::list::{eol, indent, line_start, part, replace};
use crate::{Dependency, Error, Format, Manifest, NORMAL, New};
use dx_lockfiles::packages_props::{Entry, Props, parse};

#[derive(Clone, Copy, Debug)]
pub struct PackagesProps;

fn props(text: &str) -> Result<Props, Error> {
    parse(text).map_err(|error| Error::new(error.to_string()))
}

fn entry(props: &Props, name: &str) -> Result<Entry, Error> {
    props
        .package(name)
        .cloned()
        .ok_or_else(|| Error::absent(name))
}

fn holding(text: String, name: &str) -> Result<String, Error> {
    let _entry = entry(&props(&text)?, name)?;
    Ok(text)
}

impl Format for PackagesProps {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        if new.group != NORMAL {
            return Err(Error::new(
                "NuGet has no dependency groups; add the package without one",
            ));
        }
        let found = props(text)?;
        if found.package(new.name).is_some() {
            return self.set_requirement(text, new.name, new.requirement);
        }
        let item = format!(
            "<PackageVersion Include=\"{}\" Version=\"{}\" />",
            new.name, new.requirement
        );
        let line = eol(text);
        let edited = if let Some(last) = found.packages.last() {
            let lead = indent(text, last.span.start)?;
            replace(
                text,
                last.span.end..last.span.end,
                &format!("{line}{lead}{item}"),
            )?
        } else {
            let end = found
                .end
                .ok_or_else(|| Error::new("<Project /> has no room for a package"))?;
            let group = format!("  <ItemGroup>{line}    {item}{line}  </ItemGroup>{line}");
            let start = line_start(text, end)?;
            if part(text, start..end)?.trim().is_empty() {
                replace(text, start..start, &group)?
            } else {
                replace(text, end..end, &format!("{line}{group}"))?
            }
        };
        holding(edited, new.name)
    }

    #[inline]
    fn moved(&self, _requirement: &str, version: &str) -> Option<String> {
        Some(version.to_owned())
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        Ok(Manifest {
            dependencies: props(text)?
                .packages
                .into_iter()
                .map(|package| Dependency {
                    group: NORMAL.to_owned(),
                    line: package.line,
                    name: package.name,
                    options: Vec::new(),
                    requirement: if package.exact {
                        format!("[{}]", package.version)
                    } else {
                        package.version
                    },
                })
                .collect(),
        })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let span = entry(&props(text)?, name)?.span;
        let start = line_start(text, span.start)?;
        let line = part(text, span.end..)?
            .split_inclusive('\n')
            .next()
            .unwrap_or_default();
        if part(text, start..span.start)?.trim().is_empty() && line.trim().is_empty() {
            replace(text, start..span.end.saturating_add(line.len()), "")
        } else {
            replace(text, span, "")
        }
    }

    #[inline]
    fn same_name(&self, left: &str, right: &str) -> bool {
        left.eq_ignore_ascii_case(right)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let package = entry(&props(text)?, name)?;
        let new = if package.exact && !requirement.starts_with('[') {
            format!("[{requirement}]")
        } else {
            requirement.to_owned()
        };
        holding(replace(text, package.version_span, &new)?, name)
    }
}
