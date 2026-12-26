use url::Url;

const PUBLIC_HOSTS: [&str; 25] = [
    "api.github.com",
    "api.nuget.org",
    "bitbucket.org",
    "code.dlang.org",
    "codeberg.org",
    "codeload.github.com",
    "crates.io",
    "files.pythonhosted.org",
    "gist.github.com",
    "git.sr.ht",
    "github.com",
    "gitlab.com",
    "hackage.haskell.org",
    "index.crates.io",
    "opam.ocaml.org",
    "packagist.org",
    "pub.dev",
    "pypi.org",
    "raw.githubusercontent.com",
    "registry.npmjs.org",
    "repo.packagist.org",
    "rubygems.org",
    "static.crates.io",
    "www.nuget.org",
    "www.powershellgallery.com",
];

const SHORTHANDS: [(&str, &str); 4] = [
    ("bitbucket:", "https://bitbucket.org/"),
    ("gist:", "https://gist.github.com/"),
    ("github:", "https://github.com/"),
    ("gitlab:", "https://gitlab.com/"),
];

const DEFAULT_PORTS: [(&str, u16); 2] = [("git", 9418), ("ssh", 22)];

const DIGEST_LEN: usize = 32;
pub(crate) const UNREADABLE: &str = "an unreadable address";

fn is_public(url: &Url) -> bool {
    url.port().is_none()
        && url
            .host_str()
            .is_some_and(|host| PUBLIC_HOSTS.contains(&host.to_ascii_lowercase().as_str()))
}

pub(crate) fn is_public_address(reference: &str) -> bool {
    remote(reference).is_some_and(|url| is_public(&url))
}

fn remote(reference: &str) -> Option<Url> {
    let plain = reference.trim();
    let plain = plain.strip_prefix("git+").unwrap_or(plain);
    if let Some((base, rest)) = SHORTHANDS
        .iter()
        .find_map(|&(prefix, base)| Some((base, plain.strip_prefix(prefix)?)))
    {
        return Url::parse(&format!("{base}{rest}")).ok();
    }
    if plain.contains("://") {
        return Url::parse(plain).ok();
    }
    let first = plain.split('/').next().unwrap_or_default();
    let url = match first.split_once(':') {
        Some((host, _)) => {
            let path = plain.get(host.len().saturating_add(1)..)?;
            format!("ssh://{host}/{}", path.trim_start_matches('/'))
        }
        None => format!("https://{plain}"),
    };
    Url::parse(&url).ok()
}

fn is_local(reference: &str) -> bool {
    if reference.starts_with("file:") {
        return true;
    }
    if reference.contains("://") {
        return false;
    }
    let first = reference.split(['/', '\\']).next().unwrap_or_default();
    dx_path::is_absolute(reference)
        || matches!(first, "." | "..")
        || !(first.is_empty() || first.contains(['.', ':', '@']))
}

fn site(url: &Url) -> Option<String> {
    let host = url.host_str().filter(|host| !host.is_empty())?;
    let port = url
        .port()
        .map_or_else(String::new, |port| format!(":{port}"));
    Some(format!("{}://{host}{port}", url.scheme()))
}

#[must_use]
pub(crate) fn site_address(url: &Url) -> String {
    let path = if is_public(url) {
        url.path().trim_end_matches('/')
    } else {
        ""
    };
    site(url).map_or_else(
        || UNREADABLE.to_owned(),
        |address| format!("{address}{path}"),
    )
}

fn normalized_site(url: &mut Url) -> Option<String> {
    let host = Url::parse(&format!("https://{}/", url.host_str()?)).ok()?;
    url.set_host(host.host_str()).ok()?;
    let has_default_port = url
        .port()
        .is_some_and(|port| DEFAULT_PORTS.contains(&(url.scheme(), port)));
    if has_default_port {
        url.set_port(None).ok()?;
    }
    site(url)
}

fn normalized_escape(part: &str) -> String {
    let escape = part
        .split_at_checked(2)
        .filter(|(code, _)| code.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .and_then(|(code, rest)| Some((u8::from_str_radix(code, 16).ok()?, rest)));
    match escape {
        Some((byte, rest)) if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) => {
            format!("{}{rest}", char::from(byte))
        }
        Some((byte, rest)) => format!("%{byte:02X}{rest}"),
        None => format!("%{part}"),
    }
}

fn normalized_escapes(text: &str) -> String {
    let (plain, escaped) = text.split_once('%').unwrap_or((text, ""));
    if plain.len() == text.len() {
        return text.to_owned();
    }
    let parts: String = escaped.split('%').map(normalized_escape).collect();
    format!("{plain}{parts}")
}

#[must_use]
pub(crate) fn without_query(reference: &str) -> &str {
    if is_local(reference.trim()) {
        return reference;
    }
    reference.split(['?', '#']).next().unwrap_or(reference)
}

#[must_use]
pub(crate) fn exact_address(reference: &str) -> Option<String> {
    let plain = reference.trim();
    if is_local(plain) {
        return Some(plain.to_owned());
    }
    let mut url = remote(plain)?;
    let address = normalized_site(&mut url)?;
    let path = normalized_escapes(url.path().trim_end_matches('/'));
    let full = format!("{address}{path}");
    let query = url.query().filter(|query| !query.is_empty());
    let is_shown = path.is_empty() || is_public(&url);
    if is_shown && query.is_none() {
        return Some(full);
    }
    let hashed = query.map_or_else(
        || full.clone(),
        |query| format!("{full}?{}", normalized_escapes(query)),
    );
    let digest: String = dx_digest::sha256_hex(hashed.as_bytes())
        .chars()
        .take(DIGEST_LEN)
        .collect();
    let shown = if is_shown { full } else { address };
    Some(format!("{shown}#{digest}"))
}

#[cfg(test)]
mod tests {
    use super::exact_address;

    #[test]
    fn a_private_path_is_printed_as_a_digest_without_credentials() {
        for (reference, printed) in [
            (
                "https://user:pw@github.com/o/r.git#b",
                "https://github.com/o/r.git",
            ),
            (
                "https://github.com/o/r.git?rev=a#b",
                "https://github.com/o/r.git#ce705bb392f00608bdab72e77eccb548",
            ),
            ("git+https://GitLab.com/o/r", "https://gitlab.com/o/r"),
            ("git@github.com:o/r.git", "ssh://github.com/o/r.git"),
            ("github:o/r", "https://github.com/o/r"),
            ("gist:0123", "https://gist.github.com/0123"),
            ("https://pypi.org/simple/", "https://pypi.org/simple"),
            (
                "https://github.com:8443/made-up/r",
                "https://github.com:8443#58dfe17ea334134892a8a35fbc7c7292",
            ),
            (
                "https://pkgs.example.com/made-up/simple/",
                "https://pkgs.example.com#b8dd80048b22c5bc0414c1986af6217e",
            ),
            (
                "https://made-up@pkgs.example.com:8443/made-up?t=made-up#x",
                "https://pkgs.example.com:8443#35ef34c99421b4bb94bcb47bfa54a5a4",
            ),
            (
                "https://github.com.example.com/made-up",
                "https://github.com.example.com#7ebea323267ec6c702f172f7a42a183a",
            ),
            (
                "made-up@git.example.com:made-up/r",
                "ssh://git.example.com#ed04c0335a737c4732fe62b8528d2851",
            ),
            (
                "git+ssh://git@git.example.com/made-up/r.git",
                "ssh://git.example.com#9e87fc270880291fc1dcabb15d39a64c",
            ),
            (
                "git.example.com/made-up/r",
                "https://git.example.com#f9de47e138fc7421c0dc15bbe46a85ff",
            ),
            (
                "made-up@host/made-up",
                "https://host#d9f3ed0a7f2b6dad2081776d24b1d2d1",
            ),
            (
                "https://made-up@host/?t=made-up",
                "https://host#36c7ceff83d82548fb97673f109f58fe",
            ),
            ("https://made-up@host/?", "https://host"),
            (
                "ssh://git.example.com/~made-up/r",
                "ssh://git.example.com#c48cce1a9715bd5165beca841c916f6b",
            ),
            (
                "ssh://git@Git.Example.com:22/%7Emade-up/r/",
                "ssh://git.example.com#c48cce1a9715bd5165beca841c916f6b",
            ),
            (
                "ssh://git.example.com/%7emade-up/r",
                "ssh://git.example.com#c48cce1a9715bd5165beca841c916f6b",
            ),
            ("ssh://git@GitHub.com:22/o/r", "ssh://github.com/o/r"),
            (
                "https://pkgs.example.com/%7Emade-up",
                "https://pkgs.example.com#58c0f5c65fa4c14613d6383ad843860f",
            ),
            (
                "https://PKGS.example.com:443/made-up%2f",
                "https://pkgs.example.com#2e7e3a6e6157e83b911fb9576824a6bf",
            ),
            ("file:///srv/made-up", "file:///srv/made-up"),
            ("/srv/made-up", "/srv/made-up"),
            ("../r", "../r"),
            ("vendor/r.git", "vendor/r.git"),
            (r"C:\src\r", r"C:\src\r"),
        ] {
            assert_eq!(
                exact_address(reference).as_deref(),
                Some(printed),
                "{reference}"
            );
        }
        for unreadable in ["https://[::1]:80a/made-up", "https:///"] {
            assert_eq!(exact_address(unreadable), None, "{unreadable}");
        }
    }
}
