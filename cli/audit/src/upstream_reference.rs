use crate::upstream::Unmatched;

struct Elsewhere {
    prefix: &'static str,
    repository: &'static str,
}

const ELSEWHERE: &[Elsewhere] = &[
    Elsewhere {
        prefix: "sqlite.org/",
        repository: "https://github.com/sqlite/sqlite",
    },
    Elsewhere {
        prefix: "www.sqlite.org/",
        repository: "https://github.com/sqlite/sqlite",
    },
    Elsewhere {
        prefix: "download.gnome.org/sources/libxml2/",
        repository: "https://gitlab.gnome.org/GNOME/libxml2",
    },
    Elsewhere {
        prefix: "github.com/GNOME/libxml2/",
        repository: "https://gitlab.gnome.org/GNOME/libxml2",
    },
    Elsewhere {
        prefix: "download.savannah.gnu.org/releases/freetype/",
        repository: "https://gitlab.freedesktop.org/freetype/freetype",
    },
    Elsewhere {
        prefix: "download-mirror.savannah.gnu.org/releases/freetype/",
        repository: "https://gitlab.freedesktop.org/freetype/freetype",
    },
    Elsewhere {
        prefix: "download.savannah.nongnu.org/releases/freetype/",
        repository: "https://gitlab.freedesktop.org/freetype/freetype",
    },
    Elsewhere {
        prefix: "github.com/libsdl-org/libtiff/",
        repository: "https://gitlab.com/libtiff/libtiff",
    },
    Elsewhere {
        prefix: "download.sourceforge.net/libpng/",
        repository: "https://github.com/pnggroup/libpng",
    },
    Elsewhere {
        prefix: "downloads.sourceforge.net/project/libpng/",
        repository: "https://github.com/pnggroup/libpng",
    },
];

const ARCHIVE_SUFFIXES: &[&str] = &[
    ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz", ".tar", ".zip",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Reference {
    Commit { repository: String, commit: String },
    Tag { repository: String, tag: String },
}

impl Reference {
    pub(crate) fn repository(&self) -> &str {
        match *self {
            Self::Commit { ref repository, .. } | Self::Tag { ref repository, .. } => repository,
        }
    }

    pub(crate) fn commit(remote: &str, commit: &str) -> Result<Self, Unmatched> {
        if !is_commit(commit) {
            return Err(Unmatched::NoVersion);
        }
        Ok(Self::Commit {
            repository: repository(remote)?,
            commit: commit.to_owned(),
        })
    }

    pub(crate) fn tag(remote: &str, tag: &str) -> Result<Self, Unmatched> {
        Self::named(repository(remote)?, tag)
    }

    fn named(repository: String, tag: &str) -> Result<Self, Unmatched> {
        if !tag.bytes().any(|byte| byte.is_ascii_digit()) {
            return Err(Unmatched::NoVersion);
        }
        Ok(Self::Tag {
            repository,
            tag: tag.to_owned(),
        })
    }
}

pub(crate) fn at_url(url: &str, strip_prefix: Option<&str>) -> Result<Reference, Unmatched> {
    let path = location(url, strip_prefix)?;
    if ELSEWHERE.iter().any(|entry| path.starts_with(entry.prefix)) {
        return Err(Unmatched::NoVersion);
    }
    in_archive(path)
}

pub(crate) fn at_version(
    url: &str,
    strip_prefix: Option<&str>,
    version: &str,
) -> Result<Reference, Unmatched> {
    let path = location(url, strip_prefix)?;
    match ELSEWHERE
        .iter()
        .find(|entry| path.starts_with(entry.prefix))
    {
        Some(entry) => {
            let release = version
                .split_once(".bcr.")
                .map_or(version, |(release, _)| release);
            Reference::named(entry.repository.to_owned(), release)
        }
        None => in_archive(path),
    }
}

fn location<'url>(url: &'url str, strip_prefix: Option<&str>) -> Result<&'url str, Unmatched> {
    if strip_prefix.is_some_and(|prefix| prefix.trim_matches('/').contains('/')) {
        return Err(Unmatched::PartOfRepository);
    }
    let path = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or(Unmatched::NoRepository)?;
    let path = path.strip_prefix("mirror.bazel.build/").unwrap_or(path);
    Ok(path.split(['?', '#']).next().unwrap_or(path))
}

fn in_archive(path: &str) -> Result<Reference, Unmatched> {
    let parts: Vec<&str> = path.split('/').collect();
    if let ["github.com", owner, name, rest @ ..] = parts.as_slice() {
        on_github(format!("https://github.com/{owner}/{name}"), rest)
    } else {
        on_gitlab(path)
    }
}

fn on_github(repository: String, rest: &[&str]) -> Result<Reference, Unmatched> {
    match rest {
        ["releases", "download", tag @ .., _file] => Reference::named(repository, &tag.join("/")),
        ["archive", "refs", "tags", tag @ ..] => {
            Reference::named(repository, stem(&tag.join("/"))?)
        }
        ["archive", file] => at_reference(repository, stem(file)?),
        _ => Err(Unmatched::NoVersion),
    }
}

fn on_gitlab(path: &str) -> Result<Reference, Unmatched> {
    let (project, rest) = path.split_once("/-/").ok_or(Unmatched::NoRepository)?;
    let repository = format!("https://{project}");
    match rest.split('/').collect::<Vec<_>>().as_slice() {
        ["archive", reference, _file] => at_reference(repository, reference),
        ["releases", tag, "downloads", ..] => Reference::named(repository, tag),
        _ => Err(Unmatched::NoVersion),
    }
}

fn at_reference(repository: String, reference: &str) -> Result<Reference, Unmatched> {
    if is_commit(reference) {
        Ok(Reference::Commit {
            repository,
            commit: reference.to_owned(),
        })
    } else {
        Reference::named(repository, reference)
    }
}

fn stem(file: &str) -> Result<&str, Unmatched> {
    ARCHIVE_SUFFIXES
        .iter()
        .find_map(|suffix| file.strip_suffix(suffix))
        .ok_or(Unmatched::NoVersion)
}

fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn repository(remote: &str) -> Result<String, Unmatched> {
    let url = match remote
        .strip_prefix("git@")
        .and_then(|rest| rest.split_once(':'))
    {
        Some((host, path)) => format!("https://{host}/{path}"),
        None => remote.strip_prefix("ssh://git@").map_or_else(
            || remote.to_owned(),
            |rest| format!("https://{rest}"),
        ),
    };
    if !url.starts_with("https://") {
        return Err(Unmatched::NoRepository);
    }
    let url = url.trim_end_matches('/');
    Ok(url.strip_suffix(".git").unwrap_or(url).to_owned())
}
