extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use dx_docs_serve::{Handle, Site};
    use dx_site_check::rendered::asset;
    use std::fs;
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    use std::path::{Path, PathBuf};

    const USER_SITE: &str = "DX_USER_SITE";

    struct Server {
        _site: Handle,
        port: u16,
    }

    impl Server {
        fn get(&self, path: &str) -> Response {
            request(self.port, path)
        }

        fn get_following_redirect(&self, path: &str) -> Response {
            let response = self.get(path);
            match (response.status, &response.location) {
                (302, Some(location)) => self.get(location),
                _ => response,
            }
        }

        fn start(root: PathBuf, base: &'static str) -> Self {
            let site = Site::bind("127.0.0.1", 0, root, base).expect("bind a loopback port");
            let port = site.local_addr().expect("local addr").port();
            Self {
                _site: site.spawn().expect("spawn the server"),
                port,
            }
        }
    }

    struct Response {
        body: String,
        location: Option<String>,
        status: u16,
    }

    impl Response {
        fn expect_ok(&self, path: &str) -> &Self {
            assert_eq!(self.status, 200, "{path} answered {}", self.status);
            assert!(!self.body.is_empty(), "{path} served an empty body");
            self
        }
    }

    fn request(port: u16, path: &str) -> Response {
        let mut stream =
            TcpStream::connect(("127.0.0.1", port)).expect("connect to the preview server");
        writeln!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r").expect("send request");
        let mut raw = Vec::new();
        let _unused1 = stream.read_to_end(&mut raw).expect("read response");
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or(0);
        let location = head
            .lines()
            .find_map(|line| line.strip_prefix("Location: "))
            .map(str::to_owned);
        Response {
            body: body.to_owned(),
            location,
            status,
        }
    }

    fn site() -> PathBuf {
        let path = dx_testing::env_file(USER_SITE);
        assert!(path.is_dir(), "not a directory: {}", path.display());
        path
    }

    fn routes(root: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = fs::read_dir(&dir).expect("read dir");
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push(dx_path::posix(path.strip_prefix(root).expect("under root")));
                }
            }
        }
        out.sort();
        out
    }

    fn served_routes(root: &Path) -> Vec<String> {
        routes(root)
            .into_iter()
            .filter(|route| route != ".nojekyll")
            .collect()
    }

    #[test]
    fn the_site_serves_every_page_and_asset_from_the_domain_root() {
        let root = site();
        let server = Server::start(root.clone(), "");
        for route in served_routes(&root) {
            let response = server.get(&format!("/{route}"));
            let _unused2 = response.expect_ok(&route);
        }
        let _unused3 = server.get("/").expect_ok("/");
        let _unused4 = server.get("/index.html").expect_ok("/index.html");
        let _unused5 = server
            .get("/docs/cli/commands/docs.html")
            .expect_ok("nested command page");
        assert_eq!(
            server.get("/nope.html").status,
            404,
            "an unknown route must 404"
        );
    }

    #[test]
    fn the_same_build_serves_from_a_project_subdirectory() {
        let root = site();
        let server = Server::start(root.clone(), "rules_dx");
        let _unused6 = server.get("/rules_dx/").expect_ok("subdirectory root");
        for route in served_routes(&root) {
            let response = server.get(&format!("/rules_dx/{route}"));
            let _unused7 = response.expect_ok(&route);
        }
        assert_eq!(
            server.get("/docs/cli/commands/docs.html").status,
            404,
            "a route outside the base URL must not leak out of it"
        );
    }

    #[test]
    fn a_deep_nested_command_page_resolves_its_own_relative_assets() {
        let root = site();
        let server = Server::start(root.clone(), "rules_dx");
        let page = server.get("/rules_dx/docs/cli/commands/docs.html");
        let _unused8 = page.expect_ok("nested command page");
        for logical in [
            "css/general.css",
            "css/chrome.css",
            "book.js",
            "highlight.js",
            "fonts/fonts.css",
        ] {
            let found = asset(&root, logical).expect("find the asset");
            let relative = found.strip_prefix(&root).expect("asset under the site");
            let target = format!("/rules_dx/{}", dx_path::posix(relative));
            let response = server.get(&target);
            let _unused9 = response.expect_ok(&target);
        }
    }

    #[test]
    fn every_sidebar_and_page_link_resolves_over_http() {
        let root = site();
        let server = Server::start(root.clone(), "rules_dx");
        let pages = served_routes(&root).into_iter().filter(|route| {
            Path::new(route)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
        });
        let mut visited: BTreeSet<String> = BTreeSet::new();
        for page in pages {
            let response = server.get(&format!("/rules_dx/{page}"));
            let _unused10 = response.expect_ok(&page);
            for target in links(&response.body) {
                if target.starts_with("http")
                    || target.starts_with('#')
                    || target.starts_with("data:")
                {
                    continue;
                }
                let clean = target.split('#').next().unwrap_or_default();
                if clean.is_empty() || clean == "./" || clean.starts_with('/') {
                    continue;
                }
                let resolved = resolve(page.trim_start_matches('/'), clean);
                if !visited.insert(resolved.clone()) {
                    continue;
                }
                let url = format!("/rules_dx/{resolved}");
                let linked = server.get_following_redirect(&url);
                assert_eq!(
                    linked.status, 200,
                    "{page} links to {target}, which served {}",
                    linked.status
                );
            }
        }
        assert!(
            visited.len() > 30,
            "the crawl only reached {} routes",
            visited.len()
        );
    }

    #[test]
    fn the_search_index_is_served_at_both_bases() {
        let root = site();
        let at_root = Server::start(root.clone(), "");
        let at_sub = Server::start(root.clone(), "rules_dx");
        let index_path = asset(&root, "searchindex.js").expect("find the search index");
        let index = index_path
            .file_name()
            .expect("index name")
            .to_string_lossy()
            .into_owned();
        let body = at_root.get(&format!("/{index}"));
        let _unused12 = body.expect_ok("search index");
        assert!(
            body.body.contains("window.search"),
            "the index is not the mdBook index"
        );
        let nested = at_sub.get(&format!("/rules_dx/{index}"));
        let _unused13 = nested.expect_ok("search index");
        assert_eq!(
            nested.body, body.body,
            "the index must be identical at both bases"
        );
    }

    fn links(html: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = html;
        while let Some(at) = rest.find("href=\"") {
            let tail = rest.get(at + 6..).expect("string slice within bounds");
            let Some((value, remainder)) = tail.split_once('"') else {
                break;
            };
            out.push(value.to_owned());
            rest = remainder;
        }
        out
    }

    fn resolve(from: &str, target: &str) -> String {
        let base = from.rsplit_once('/').map_or("", |(dir, _)| dir);
        let mut segments: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
        for part in target.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    let _unused14 = segments.pop();
                }
                other => segments.push(other),
            }
        }
        segments.join("/")
    }
}
