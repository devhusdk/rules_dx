use dx_manifest::{Dependency, Error, Format, Manifest, New};
use dx_manifest_code::{Change, Editor, Item, Kind, List, Quote, Reader, Syntax, Value, checked};

mod requirement;
#[cfg(test)]
mod tests;

const SYNTAX: Syntax = Syntax {
    file: "a Package.swift",
    advice: "Write one `let package = Package(...)` with plain values, and each package as `.package(url: \"https://github.com/apple/swift-log\", from: \"1.6.0\")`",
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    quotes: &[
        Quote {
            mark: "\"\"\"",
            code: &["\\("],
        },
        Quote {
            mark: "\"",
            code: &["\\("],
        },
    ],
    word_lists: &[],
    symbol: Some('.'),
    long_brackets: false,
    sigils: false,
    pairs: &[":"],
    operators: &["..<", "..."],
    constants: &["true", "false", "nil"],
    calls: true,
    trailing_comma: true,
    indent: "    ",
};

const FILE: &str = "Package.swift";
const AFTER_DEPENDENCIES: &[&str] = &[
    "targets",
    "swiftLanguageModes",
    "swiftLanguageVersions",
    "cLanguageStandard",
    "cxxLanguageStandard",
];

#[derive(Clone, Copy, Debug)]
pub struct PackageSwift;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Contents {
    pub packages: Vec<Package>,
    pub products: Vec<Product>,
    pub arguments: List,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub location: String,
    pub requirement: String,
    pub options: Vec<String>,
    pub line: usize,
    pub required: Option<core::ops::Range<usize>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Product {
    pub name: String,
    pub package: Option<String>,
    pub in_test: bool,
    pub line: usize,
}

#[inline]
pub fn parse(text: &str) -> Result<Contents, Error> {
    let mut reader = Reader::new(&SYNTAX, text)?;
    let mut package = None;
    while !reader.done() {
        let line = reader.line();
        if reader.word("import") {
            reader.need_word("PackageDescription")?;
        } else if package.is_none() && reader.word("let") {
            reader.need_word("package")?;
            reader.need_mark("=")?;
            reader.need_word("Package")?;
            if !reader.at_mark("(") {
                return Err(reader.unexpected());
            }
            package = Some(reader.arguments()?);
        } else {
            return Err(reader.unexpected());
        }
        if !reader.on_new_line() && !reader.mark(";") {
            return Err(if reader.line() == line {
                reader.unexpected()
            } else {
                reader.error(line, "the statement does not end")
            });
        }
    }
    let Some(arguments) = package else {
        return Err(Error::new(
            "Package.swift has no `let package = Package(...)`",
        ));
    };
    let packages = list(&reader, arguments.get("dependencies"))?
        .iter()
        .map(|item| read_package(&reader, item))
        .collect::<Result<_, Error>>()?;
    let mut products = Vec::new();
    for target in list(&reader, arguments.get("targets"))? {
        let (kind, target) = call(&reader, &target.value)?;
        for used in list(&reader, target.get("dependencies"))? {
            products.extend(read_product(&reader, used, kind == "testTarget")?);
        }
    }
    Ok(Contents {
        packages,
        products,
        arguments,
    })
}

fn refused(reader: &Reader<'_>, value: &Value) -> Error {
    reader.logic(value.line, reader.written(value.span.clone()))
}

fn list<'value>(
    reader: &Reader<'_>,
    value: Option<&'value Value>,
) -> Result<&'value [Item], Error> {
    let Some(value) = value else {
        return Ok(&[]);
    };
    value
        .list()
        .map(|list| list.items.as_slice())
        .ok_or_else(|| refused(reader, value))
}

fn call<'value>(
    reader: &Reader<'_>,
    value: &'value Value,
) -> Result<(&'value str, &'value List), Error> {
    match &value.kind {
        Kind::Call(name, arguments) => Ok((name.rsplit('.').next().unwrap_or(name), arguments)),
        _ => Err(refused(reader, value)),
    }
}

fn read_product(reader: &Reader<'_>, used: &Item, in_test: bool) -> Result<Option<Product>, Error> {
    let value = &used.value;
    let product = |name: &str, package: Option<&str>| Product {
        name: name.to_owned(),
        package: package.map(str::to_owned),
        in_test,
        line: value.line,
    };
    if let Some(name) = value.text() {
        return Ok(Some(product(name, None)));
    }
    let (kind, arguments) = call(reader, value)?;
    let field = |key: &str| arguments.get(key).and_then(Value::text);
    let Some(name) = field("name") else {
        return Err(refused(reader, value));
    };
    Ok(match kind {
        "product" => Some(product(name, field("package"))),
        "byName" => Some(product(name, None)),
        _ => None,
    })
}

fn read_package(reader: &Reader<'_>, item: &Item) -> Result<Package, Error> {
    let value = &item.value;
    let (kind, arguments) = call(reader, value)?;
    let location = ["url", "id", "path"]
        .iter()
        .find_map(|key| arguments.get(key))
        .and_then(Value::text);
    let (true, Some(location)) = (kind == "package", location) else {
        return Err(refused(reader, value));
    };
    let mut package = Package {
        location: location.to_owned(),
        requirement: String::new(),
        options: Vec::new(),
        line: value.line,
        required: None,
    };
    for argument in &arguments.items {
        let key = argument.key.as_ref().map(|key| key.text.as_str());
        if matches!(key, Some("url" | "id")) {
            continue;
        }
        if let Some(requirement) = requirement::read(reader, argument)? {
            if package.required.is_some() {
                return Err(refused(reader, &argument.value));
            }
            package.requirement = requirement;
            package.required = Some(argument.span.clone());
        } else {
            package
                .options
                .push(reader.written(argument.span.clone()).to_owned());
        }
    }
    Ok(package)
}

fn normal(location: &str) -> String {
    let location = location.trim_end_matches('/');
    let location = location.strip_suffix(".git").unwrap_or(location);
    let location = location
        .split_once("://")
        .map_or(location, |(_, rest)| rest);
    let location = location.split_once('@').map_or(location, |(_, rest)| rest);
    location.replace(':', "/").to_lowercase()
}

impl Package {
    #[inline]
    #[must_use]
    pub fn is(&self, name: &str) -> bool {
        same_package(&self.location, name)
    }

    #[inline]
    #[must_use]
    pub fn is_local(&self) -> bool {
        self.options
            .iter()
            .any(|option| option.starts_with("path:"))
    }

    fn require(&self, editor: &mut Editor<'_>, code: &str) -> Result<(), Error> {
        let Some(span) = &self.required else {
            return Err(Error {
                line: Some(self.line),
                message: format!(
                    "`{}` has no version to change. It uses {}. Give it a version by hand first.",
                    self.location,
                    self.options.join(", ")
                ),
            });
        };
        editor.replace(span.clone(), code);
        Ok(())
    }
}

fn same_package(location: &str, name: &str) -> bool {
    let location = normal(location);
    let name = normal(name);
    location
        .strip_suffix(&name)
        .is_some_and(|rest| !name.is_empty() && (rest.is_empty() || rest.ends_with('/')))
}

fn located(name: &str) -> Result<(&'static str, String), Error> {
    if name.contains("://") || name.starts_with("git@") {
        return Ok(("url", name.to_owned()));
    }
    if name.matches('.').count() == 1 && !name.contains('/') {
        return Ok(("id", name.to_owned()));
    }
    if name
        .split_once('/')
        .is_some_and(|(host, _)| host.contains('.'))
    {
        return Ok(("url", format!("https://{name}")));
    }
    Err(Error::new(format!(
        "`{name}` is not a Swift package address. Write the whole address, such as `https://github.com/apple/swift-log`."
    )))
}

impl PackageSwift {
    #[inline]
    pub fn requirement_code(requirement: &str) -> Result<String, Error> {
        requirement::write(requirement).map(|(_, code)| code)
    }

    #[inline]
    #[must_use]
    pub fn template(project: &str) -> String {
        let name: String = project
            .chars()
            .filter(|ch| !ch.is_control() && !matches!(ch, '"' | '\\'))
            .collect();
        let name = if name.trim().is_empty() {
            "app"
        } else {
            name.trim()
        };
        format!(
            r#"// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "{name}",
    dependencies: [],
    targets: []
)
"#
        )
    }
}

impl Format for PackageSwift {
    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = parse(text)?
            .packages
            .into_iter()
            .map(|package| Dependency {
                name: package.location,
                requirement: package.requirement,
                group: String::new(),
                options: package.options,
                line: package.line,
            })
            .collect();
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        let contents = parse(text)?;
        if !new.group.is_empty() {
            return Err(Error::new(format!(
                "Package.swift has no groups, so it can't take `{}`. Add the package without a group, and use it only in a `.testTarget`.",
                new.group
            )));
        }
        let (requirement, code) = requirement::write(new.requirement)?;
        let mut editor = Editor::new(&SYNTAX, text);
        let same = contents
            .packages
            .iter()
            .find(|package| package.is(new.name));
        let name = if let Some(package) = same {
            package.require(&mut editor, &code)?;
            package.location.clone()
        } else {
            let (label, location) = located(new.name)?;
            let item = format!(".package({label}: \"{location}\", {code})");
            let arguments = &contents.arguments;
            let next = arguments.items.iter().find(|argument| {
                argument
                    .key
                    .as_ref()
                    .is_some_and(|key| AFTER_DEPENDENCIES.contains(&key.text.as_str()))
            });
            if let Some(list) = arguments.get("dependencies").and_then(Value::list) {
                editor.insert_item(list, &item);
            } else if let Some(next) = next {
                editor.insert_before(next, "dependencies: ", &item);
            } else {
                editor.insert_item(arguments, &format!("dependencies: [{item}]"));
            }
            location
        };
        let groups = [String::new()];
        let change = Change::Put(&name, &requirement, &groups);
        checked(self, FILE, text, editor.finish(), &change)
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        requirement::moved(requirement, version)
    }

    #[inline]
    fn same_name(&self, left: &str, right: &str) -> bool {
        same_package(left, right) || same_package(right, left)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let contents = parse(text)?;
        let (requirement, code) = requirement::write(requirement)?;
        let Some(package) = contents.packages.iter().find(|package| package.is(name)) else {
            return Err(Error::absent(name));
        };
        let mut editor = Editor::new(&SYNTAX, text);
        package.require(&mut editor, &code)?;
        let change = Change::Require(&package.location, &requirement);
        checked(self, FILE, text, editor.finish(), &change)
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let contents = parse(text)?;
        let found = contents
            .packages
            .iter()
            .position(|package| package.is(name));
        let (Some(at), Some(list)) = (
            found,
            contents.arguments.get("dependencies").and_then(Value::list),
        ) else {
            return Err(Error::absent(name));
        };
        let location = contents
            .packages
            .get(at)
            .map_or(name, |package| &package.location);
        let used = contents.products.iter().find(|product| {
            product.package.as_ref().is_some_and(|used| {
                normal(location).rsplit('/').next() == Some(&used.to_lowercase())
            })
        });
        if let Some(product) = used {
            return Err(Error {
                line: Some(product.line),
                message: format!(
                    "a target still uses `{}` from `{location}`. Remove that line first.",
                    product.name
                ),
            });
        }
        let mut editor = Editor::new(&SYNTAX, text);
        editor.remove_items(list, &[at]);
        checked(self, FILE, text, editor.finish(), &Change::Remove(location))
    }
}
