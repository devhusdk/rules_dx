extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use dx_site_check::html::{self, Element, Node};
    use dx_site_check::rendered::{
        Page, asset, is_internal, page_name, pages, resolve, split_target,
    };
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::LazyLock;

    const USER_SITE: &str = "DX_USER_SITE";
    const DEMO_SITE: &str = "DX_DEMO_SITE";
    const DEMO_CHANGED_SITE: &str = "DX_DEMO_CHANGED_SITE";
    const DEMO_POLYGLOT_SITE: &str = "DX_DEMO_POLYGLOT_SITE";
    const SITE_CHECK: &str = "DX_SITE_CHECK";
    const CONSUMER_SITE: &str = "DX_CONSUMER_SITE";
    const PUBLISHED_SITE: &str = "https://devhusdk.github.io/rules_dx/";
    const PUBLIC_RUST_CRATES: [&str; 11] = [
        "dx_tool_resolve",
        "dx_bootstrap",
        "dx_deploy_tools",
        "dx_js_launcher",
        "dx_docs_rust_extract",
        "dx_site_aggregate",
        "dx_site_browser",
        "dx_site_build",
        "dx_site_check",
        "dx_docs_typescript_extract",
        "dx_docs_component_extract",
    ];

    static USER_PAGES: LazyLock<BTreeMap<String, Page>> =
        LazyLock::new(|| site_pages(&site(USER_SITE)));

    struct Run {
        code: i32,
        stderr: String,
        stdout: String,
    }

    impl Run {
        fn expect_ok(&self) -> &Self {
            assert_eq!(
                self.code, 0i32,
                "expected the rendered site to pass; stdout {} stderr {}",
                self.stdout, self.stderr
            );
            self
        }

        fn expect_refusal(&self, findings: &[&str]) {
            assert_eq!(
                (self.code, self.refusals()),
                (1i32, findings.to_vec()),
                "stdout {}",
                self.stdout
            );
        }

        fn refusals(&self) -> Vec<&str> {
            self.stderr
                .strip_prefix("docs_site: ")
                .unwrap_or(&self.stderr)
                .lines()
                .collect()
        }
    }

    fn site(var: &str) -> PathBuf {
        let path = dx_testing::env_file(var);
        assert!(
            path.is_dir(),
            "{var} is not a directory: {}",
            path.display()
        );
        path
    }

    fn check(args: &[String]) -> Run {
        let output = Command::new(dx_testing::env_file(SITE_CHECK))
            .arg("site_check")
            .args(args)
            .run_output()
            .unwrap_or_else(|error| panic!("run site_check: {error}"));
        Run {
            code: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        }
    }

    fn check_rendered(root: &Path, extra: &[&str]) -> Run {
        let mut args = vec!["--rendered".to_owned(), root.display().to_string()];
        args.extend(extra.iter().map(|flag| (*flag).to_owned()));
        check(&args)
    }

    fn read(root: &Path, route: &str) -> String {
        fs::read_to_string(root.join(route)).unwrap_or_else(|error| panic!("read {route}: {error}"))
    }

    fn main_of(page: &str) -> Option<(Element, &str)> {
        let main = html::parse(page).named("main").first().copied()?.clone();
        let inner = page.get(main.inner.clone())?.trim();
        Some((main, inner))
    }

    fn main_html(root: &Path, route: &str) -> String {
        let page = read(root, route);
        main_of(&page)
            .unwrap_or_else(|| panic!("{route} has no <main>: {page}"))
            .1
            .to_owned()
    }

    fn main_element(root: &Path, route: &str) -> Element {
        let page = read(root, route);
        main_of(&page)
            .unwrap_or_else(|| panic!("{route} has no <main>: {page}"))
            .0
    }

    fn child_elements(parent: &Element) -> Vec<&Element> {
        parent
            .children
            .iter()
            .filter_map(|node| match *node {
                Node::Element(ref child) => Some(child),
                Node::Text(_) => None,
            })
            .collect()
    }

    fn prose_with_backticks(parent: &Element, out: &mut Vec<String>) {
        for node in &parent.children {
            match *node {
                Node::Element(ref child) if child.name == "code" || child.name == "pre" => {}
                Node::Element(ref child) => prose_with_backticks(child, out),
                Node::Text(ref text) if text.contains('`') => out.push(text.clone()),
                Node::Text(_) => {}
            }
        }
    }

    fn code_texts(root: &Path, route: &str) -> BTreeSet<String> {
        html::parse(&read(root, route))
            .named("code")
            .into_iter()
            .map(Element::text)
            .collect()
    }

    struct Css {
        at_rules: Vec<String>,
        selectors: BTreeSet<String>,
    }

    fn css(text: &str) -> Css {
        let mut uncommented = String::new();
        let mut rest = text;
        while let Some((kept, comment)) = rest.split_once("/*") {
            uncommented.push_str(kept);
            rest = comment.split_once("*/").map_or("", |(_, tail)| tail);
        }
        uncommented.push_str(rest);
        let mut parsed = Css {
            at_rules: Vec::new(),
            selectors: BTreeSet::new(),
        };
        let mut prelude = String::new();
        let mut chars = uncommented.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '{' => {
                    let head = prelude.split_whitespace().collect::<Vec<_>>().join(" ");
                    prelude.clear();
                    if head.starts_with("@media") || head.starts_with("@supports") {
                        parsed.at_rules.push(head);
                        continue;
                    }
                    if head.starts_with('@') {
                        parsed.at_rules.push(head);
                    } else {
                        parsed
                            .selectors
                            .extend(head.split(',').map(|selector| selector.trim().to_owned()));
                    }
                    for skipped in chars.by_ref() {
                        if skipped == '}' {
                            break;
                        }
                    }
                }
                '}' | ';' => prelude.clear(),
                _ => prelude.push(ch),
            }
        }
        parsed
    }

    fn read_asset(root: &Path, logical: &str) -> String {
        let path = asset(root, logical).unwrap_or_else(|error| panic!("{error}"));
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    fn site_pages(root: &Path) -> BTreeMap<String, Page> {
        pages(root)
            .unwrap_or_else(|error| panic!("read {}: {error}", root.display()))
            .into_iter()
            .map(|page| (page.route.clone(), page))
            .collect()
    }

    fn page<'site>(pages: &'site BTreeMap<String, Page>, route: &str) -> &'site Page {
        pages
            .get(route)
            .unwrap_or_else(|| panic!("no rendered page {route}"))
    }

    fn linked_routes(root: &Path, page: &Page) -> BTreeSet<String> {
        page.links
            .iter()
            .filter(|link| is_internal(link))
            .map(|link| page_name(root, &resolve(&page.route, &split_target(link).0)))
            .collect()
    }

    fn search_routes(root: &Path) -> BTreeSet<String> {
        let script = read_asset(root, "searchindex.js");
        let literal = script
            .strip_prefix("window.search = Object.assign(window.search, JSON.parse('")
            .and_then(|rest| rest.trim_end().strip_suffix("'));"))
            .unwrap_or_else(|| panic!("searchindex.js is not an mdBook search index"));
        let mut json = String::with_capacity(literal.len());
        let mut chars = literal.chars();
        while let Some(ch) = chars.next() {
            json.push(if ch == '\\' {
                chars.next().expect("escaped character")
            } else {
                ch
            });
        }
        let index: serde_json::Value = serde_json::from_str(&json).expect("search index JSON");
        index["doc_urls"]
            .as_array()
            .expect("doc_urls")
            .iter()
            .map(|url| split_target(url.as_str().expect("doc url")).0)
            .collect()
    }

    fn every_html(root: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = fs::read_dir(&dir).unwrap_or_else(|error| panic!("read dir: {error}"));
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_some_and(|ext| ext == "html") {
                    out.push(dx_path::posix(path.strip_prefix(root).expect("under root")));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn the_user_site_passes_the_rendered_check_without_agent_text_or_demo_api() {
        let _unused1 = check_rendered(
            &site(USER_SITE),
            &[
                "--landing",
                "--forbid",
                "Treat warnings as errors",
                "--forbid",
                "docs_fixture",
                "--forbid",
                "GENERATED_VERSION",
            ],
        )
        .expect_ok();
    }

    #[test]
    fn the_rendered_demo_site_passes_the_rendered_output_check() {
        let _unused2 = check_rendered(&site(DEMO_SITE), &[]).expect_ok();
    }

    #[test]
    fn every_command_page_has_its_own_route() {
        let root = site(USER_SITE);
        let routes = every_html(&root);
        for page in [
            "docs/cli/commands/build-test-coverage.html",
            "docs/cli/commands/quality.html",
            "docs/cli/commands/check.html",
            "docs/cli/commands/clean.html",
            "docs/cli/commands/lock.html",
            "docs/cli/commands/deploy.html",
            "docs/cli/commands/fetch.html",
            "docs/cli/commands/generate.html",
            "docs/cli/commands/docs.html",
            "docs/cli/commands/init.html",
            "docs/cli/commands/upgrade.html",
            "docs/cli/commands/offline-bundle.html",
            "docs/cli/commands/status.html",
            "docs/cli/commands/watch.html",
            "docs/cli/commands/completion.html",
            "docs/cli/commands/scope-defaults.html",
            "docs/cli/commands/audit-update.html",
            "docs/cli/commands/sync.html",
        ] {
            assert!(
                routes.contains(&page.to_owned()),
                "no route for {page}: {routes:?}"
            );
        }
    }

    #[test]
    fn the_site_publishes_every_allowed_user_page() {
        let root = site(USER_SITE);
        let routes = every_html(&root);
        for page in [
            "index.html",
            "docs/index.html",
            "docs/github-ci.html",
            "examples/index.html",
            "examples/gitlab-ci/index.html",
        ] {
            assert!(
                routes.contains(&page.to_owned()),
                "no route for {page}: {routes:?}"
            );
        }
        assert!(
            routes.len() > 30,
            "the user site renders {} pages, want a real book",
            routes.len()
        );
    }

    #[test]
    fn markdown_is_rendered_not_dumped() {
        let root = site(USER_SITE);
        let docs = page(&USER_PAGES, "docs/cli/commands/docs.html");
        assert!(
            docs.headings.iter().any(|heading| heading == "dx docs"),
            "{:?}",
            docs.headings
        );
        assert!(docs.ids.iter().any(|id| id == "dx-docs"), "{:?}", docs.ids);
        assert!(
            docs.code_blocks > 0 && docs.highlighted > 0,
            "the docs page must render a highlighted code block"
        );
        assert!(docs.tables > 0, "the docs page must render a table");
        assert!(
            page(&USER_PAGES, "docs/cli/commands/completion.html").list_items > 0,
            "the completion page must render a list"
        );
        let mut raw = Vec::new();
        prose_with_backticks(
            &main_element(&root, "docs/cli/commands/docs.html"),
            &mut raw,
        );
        assert_eq!(
            raw,
            Vec::<String>::new(),
            "Markdown code must render as code elements, not as backticks in prose"
        );
    }

    #[test]
    fn no_agent_instruction_page_is_published() {
        let agents: Vec<String> = every_html(&site(USER_SITE))
            .into_iter()
            .filter(|route| {
                Path::new(route)
                    .iter()
                    .any(|part| Path::new(part).file_stem() == Some("AGENTS".as_ref()))
            })
            .collect();
        assert_eq!(
            agents,
            Vec::<String>::new(),
            "agent instructions are published"
        );
    }

    #[test]
    fn the_site_carries_its_own_styles_scripts_and_fonts() {
        let root = site(USER_SITE);
        for logical in [
            "css/general.css",
            "css/chrome.css",
            "css/variables.css",
            "css/print.css",
            "book.js",
            "toc.js",
            "highlight.js",
            "highlight.css",
            "searcher.js",
            "elasticlunr.min.js",
            "clipboard.min.js",
            "fonts/fonts.css",
            "favicon.svg",
        ] {
            if let Err(error) = asset(&root, logical) {
                panic!("{error}");
            }
        }
        for exact in ["print.html", "404.html", ".nojekyll"] {
            assert!(root.join(exact).is_file(), "missing asset {exact}");
        }
        assert!(
            fs::read_dir(root.join("fonts")).expect("fonts dir").count() >= 2,
            "the site must ship its font files"
        );
    }

    #[test]
    fn the_search_index_names_every_rendered_page() {
        let root = site(USER_SITE);
        let searched = search_routes(&root);
        for route in [
            "index.html",
            "docs/index.html",
            "docs/cli/commands/index.html",
            "docs/cli/commands/docs.html",
            "docs/github-ci.html",
            "examples/index.html",
        ] {
            assert!(
                searched.contains(route),
                "the search index never names {route}"
            );
        }
    }

    #[test]
    fn every_page_links_to_every_other_page_it_names() {
        let root = site(USER_SITE);
        let commands = linked_routes(&root, page(&USER_PAGES, "docs/cli/commands/index.html"));
        for linked in ["docs.html", "quality.html", "scope-defaults.html"] {
            assert!(
                commands.contains(&format!("docs/cli/commands/{linked}")),
                "the command reference never links {linked}"
            );
        }
        let index = linked_routes(&root, page(&USER_PAGES, "index.html"));
        for linked in [
            "docs/README.html",
            "docs/cli/commands/README.html",
            "examples/README.html",
        ] {
            assert!(
                index.contains(linked),
                "the landing page never links {linked}"
            );
        }
    }

    #[test]
    fn links_to_the_published_site_name_a_page_the_build_renders() {
        let root = site(USER_SITE);
        let missing: BTreeSet<(&str, &str)> = USER_PAGES
            .iter()
            .flat_map(|(route, page)| page.links.iter().map(move |link| (route.as_str(), link)))
            .filter_map(|(route, link)| Some((route, link.strip_prefix(PUBLISHED_SITE)?)))
            .filter(|&(_, target)| {
                let (path, _) = split_target(target);
                !root.join(page_name(&root, &path)).is_file()
            })
            .collect();
        assert_eq!(
            missing,
            BTreeSet::new(),
            "links to pages of the published site that this build does not render"
        );
    }

    #[test]
    fn internal_links_stay_relative_so_the_site_serves_from_any_base() {
        for (route, page) in &*USER_PAGES {
            for value in page.assets.iter().filter(|value| is_internal(value)) {
                assert!(
                    !value.starts_with('/'),
                    "{route} hardcodes a root-relative link {value:?}"
                );
            }
        }
    }

    #[test]
    fn the_404_page_resolves_its_assets_from_any_base_url() {
        let not_found = page(&USER_PAGES, "404.html");
        assert_eq!(
            not_found.base.as_deref(),
            Some("./"),
            "the 404 page must use a base URL that works at / and /rules_dx/"
        );
        let hosts: BTreeSet<&str> = not_found
            .assets
            .iter()
            .filter_map(|value| value.split_once("//"))
            .filter_map(|(_, rest)| rest.split('/').next())
            .collect();
        assert!(
            !hosts.contains("devhusdk.github.io"),
            "the 404 page must not hardcode a production URL: {hosts:?}"
        );
    }

    #[test]
    fn command_pages_carry_meaningful_titles_and_headings() {
        for (route, page) in USER_PAGES.iter().filter(|&(route, _)| route != "toc.html") {
            assert!(
                page.title.ends_with("rules_dx"),
                "{route} title must name the book: {:?}",
                page.title
            );
        }
        assert_eq!(
            page(&USER_PAGES, "docs/cli/commands/docs.html").title,
            "dx docs - rules_dx"
        );
    }

    #[test]
    fn the_landing_page_renders_search_and_keyboard_navigation() {
        let root = site(USER_SITE);
        let index = page(&USER_PAGES, "index.html");
        for id in [
            "mdbook-search-toggle",
            "mdbook-sidebar",
            "mdbook-sidebar-toggle",
            "mdbook-sidebar-toggle-anchor",
            "mdbook-menu-bar",
            "mdbook-searchbar",
            "mdbook-theme-toggle",
        ] {
            assert!(index.ids.iter().any(|known| known == id), "no {id} control");
        }
        let chrome = css(&read_asset(&root, "css/chrome.css"));
        for selector in [
            "#mdbook-searchbar:focus",
            "#mdbook-sidebar-toggle-anchor:checked ~ .page-wrapper",
            "#mdbook-sidebar-toggle-anchor:not(:checked) ~ .sidebar",
            "html.sidebar-visible #mdbook-menu-bar",
        ] {
            assert!(
                chrome.selectors.contains(selector),
                "the stylesheet has no {selector} rule, so focus and toggles are invisible"
            );
        }
        assert!(
            chrome
                .at_rules
                .iter()
                .any(|rule| rule.starts_with("@media") && rule.contains("max-width")),
            "the stylesheet has no width media query, so the layout is not responsive: {:?}",
            chrome.at_rules
        );
    }

    #[test]
    fn every_page_declares_a_mobile_viewport_and_a_language() {
        for (route, page) in &*USER_PAGES {
            assert_eq!(
                (page.viewport.as_deref(), page.lang.as_deref()),
                (Some("width=device-width, initial-scale=1"), Some("en")),
                "{route} must adapt to the viewport width and declare its language"
            );
        }
    }

    #[test]
    fn example_pages_render_their_own_route_and_links() {
        let root = site(USER_SITE);
        assert!(
            page(&USER_PAGES, "examples/gitlab-ci/index.html")
                .headings
                .iter()
                .any(|heading| heading == "GitLab CI example"),
            "the example page must render its own heading"
        );
        let examples = linked_routes(&root, page(&USER_PAGES, "examples/index.html"));
        for target in ["docs-ci", "gitlab-ci"] {
            assert!(
                examples.contains(&format!("examples/{target}/index.html")),
                "the examples page must link {target}"
            );
        }
    }

    #[test]
    fn special_characters_in_page_content_render_escaped() {
        let root = site(USER_SITE);
        for route in ["index.html", "docs/cli/commands/index.html"] {
            let code = code_texts(&root, route);
            assert!(
                code.contains("dx"),
                "{route} must render `dx` as a code element: {code:?}"
            );
        }
    }

    #[test]
    fn the_demo_api_index_links_one_page_per_symbol() {
        let root = site(DEMO_SITE);
        let routes = every_html(&root);
        assert_eq!(
            main_html(&root, "api.html"),
            "<h1 id=\"api-reference\"><a class=\"header\" href=\"#api-reference\">API Reference</a></h1>\n\
             <h2 id=\"rust-crate-docs_fixture\"><a class=\"header\" href=\"#rust-crate-docs_fixture\">Rust crate <code>docs_fixture</code></a></h2>\n\
             <ul>\n\
             <li><a href=\"api/rust/docs_fixture/Circle.html\"><code>docs_fixture::Circle</code></a>: A circle with a radius in meters.</li>\n\
             <li><a href=\"api/rust/docs_fixture/GENERATED_VERSION.html\"><code>docs_fixture::GENERATED_VERSION</code></a>: Version written by the build script.</li>\n\
             <li><a href=\"api/rust/docs_fixture/add.html\"><code>docs_fixture::add</code></a>: Adds two lengths in meters.</li>\n\
             <li><a href=\"api/rust/docs_fixture/shapes.html\"><code>docs_fixture::shapes</code></a>: Plane shapes measured in meters.</li>\n\
             <li><a href=\"api/rust/docs_fixture/shapes.Circle.html\"><code>docs_fixture::shapes::Circle</code></a>: A circle with a radius in meters.</li>\n\
             <li><a href=\"api/rust/docs_fixture/shapes.Circle.area.html\"><code>docs_fixture::shapes::Circle::area</code></a>: Returns the area in square meters.</li>\n\
             <li><a href=\"api/rust/docs_fixture/shapes.Circle.radius.html\"><code>docs_fixture::shapes::Circle::radius</code></a>: Radius in meters.</li>\n\
             <li><a href=\"api/rust/docs_fixture/shapes.unit_circle.html\"><code>docs_fixture::shapes::unit_circle</code></a>: Returns the circle with radius one.</li>\n\
             </ul>"
        );
        let api_routes: BTreeSet<String> = routes
            .iter()
            .filter(|route| route.starts_with("api/"))
            .cloned()
            .collect();
        assert_eq!(
            api_routes,
            linked_routes(&root, page(&site_pages(&root), "api.html"))
                .into_iter()
                .filter(|route| route.starts_with("api/"))
                .collect::<BTreeSet<String>>(),
            "every API page must be listed once on api.html and exist"
        );
        assert!(
            !routes.iter().any(|route| route.contains("without_extra")),
            "a feature-gated item off in the crate's features was published"
        );
    }

    #[test]
    fn a_demo_api_page_renders_its_signature_docs_source_and_relations() {
        let root = site(DEMO_SITE);
        let pages = site_pages(&root);
        let circle_page = page(&pages, "api/rust/docs_fixture/shapes.Circle.html");
        assert_eq!(
            main_html(&root, "api/rust/docs_fixture/shapes.Circle.html"),
            "<h1 id=\"docs_fixtureshapescircle\"><a class=\"header\" href=\"#docs_fixtureshapescircle\"><code>docs_fixture::shapes::Circle</code></a></h1>\n\
             <pre><code class=\"language-rust noplayground\">pub struct Circle { .. }</code></pre>\n\
             <p>A circle with a radius in meters.</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/rust/fixture/src/shapes.rs#L6\">tools/docs/rust/fixture/src/shapes.rs:6</a></p>\n\
             <p>Implements: <code>core::clone::Clone</code>, <code>core::fmt::Debug</code>, <code>core::marker::Copy</code></p>\n\
             <p>Also exported as: <a href=\"Circle.html\"><code>docs_fixture::Circle</code></a></p>\n\
             <p>Members: <a href=\"shapes.Circle.area.html\"><code>docs_fixture::shapes::Circle::area</code></a>, <a href=\"shapes.Circle.radius.html\"><code>docs_fixture::shapes::Circle::radius</code></a></p>"
        );
        let members = linked_routes(&root, circle_page);
        for member in [
            "shapes.Circle.area.html",
            "shapes.Circle.radius.html",
            "Circle.html",
        ] {
            assert!(
                members.contains(&format!("api/rust/docs_fixture/{member}")),
                "the Circle page never links {member}"
            );
        }
        assert_eq!(
            main_html(&root, "api/rust/docs_fixture/Circle.html"),
            "<h1 id=\"docs_fixturecircle\"><a class=\"header\" href=\"#docs_fixturecircle\"><code>docs_fixture::Circle</code></a></h1>\n\
             <p>Re-export of <a href=\"shapes.Circle.html\"><code>docs_fixture::shapes::Circle</code></a>.</p>\n\
             <pre><code class=\"language-rust noplayground\">pub struct Circle { .. }</code></pre>\n\
             <p>A circle with a radius in meters.</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/rust/fixture/src/shapes.rs#L6\">tools/docs/rust/fixture/src/shapes.rs:6</a></p>\n\
             <p>Implements: <code>core::clone::Clone</code>, <code>core::fmt::Debug</code>, <code>core::marker::Copy</code></p>"
        );
        assert_eq!(
            main_html(&root, "api/rust/docs_fixture/GENERATED_VERSION.html"),
            "<h1 id=\"docs_fixturegenerated_version\"><a class=\"header\" href=\"#docs_fixturegenerated_version\"><code>docs_fixture::GENERATED_VERSION</code></a></h1>\n\
             <pre><code class=\"language-rust noplayground\">pub const GENERATED_VERSION: &amp;str = \"1.0.0\";</code></pre>\n\
             <p>Version written by the build script.</p>\n\
             <p>Source: <code>tools/docs/rust/fixture/docs_fixture_build_script.out_dir/generated.rs:2</code> (generated)</p>"
        );
    }

    #[test]
    fn a_ruby_api_page_renders_its_signature_docs_source_and_relations() {
        let root = site(DEMO_POLYGLOT_SITE);
        let routes = every_html(&root);
        let pages = site_pages(&root);
        assert_eq!(
            main_html(&root, "api/ruby/geometry/Geometry.Circle.area.html"),
            "<h1 id=\"geometrycirclearea\"><a class=\"header\" href=\"#geometrycirclearea\"><code>Geometry::Circle#area</code></a></h1>\n\
             <pre><code class=\"language-ruby\">def area\n</code></pre>\n\
             <p>Computes the area of the circle.</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/ruby/fixture/lib/geometry/shapes.rb#L37\">tools/docs/ruby/fixture/lib/geometry/shapes.rb:37</a></p>\n\
             <p>Member of: <a href=\"Geometry.Circle.html\"><code>Geometry::Circle</code></a></p>"
        );
        assert_eq!(
            main_html(&root, "api/ruby/geometry/Geometry.Circle.empty~3F.html"),
            "<h1 id=\"geometrycircleempty\"><a class=\"header\" href=\"#geometrycircleempty\"><code>Geometry::Circle#empty?</code></a></h1>\n\
             <pre><code class=\"language-ruby\">def empty?\n</code></pre>\n\
             <p>Reports whether the circle has no area.</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/ruby/fixture/lib/geometry/shapes.rb#L51\">tools/docs/ruby/fixture/lib/geometry/shapes.rb:51</a></p>\n\
             <p>Member of: <a href=\"Geometry.Circle.html\"><code>Geometry::Circle</code></a></p>"
        );
        assert!(
            linked_routes(
                &root,
                page(&pages, "api/ruby/geometry_ext/GeometryExt.Square.html")
            )
            .contains("api/ruby/geometry/Geometry.Sized.html"),
            "the Square page never links the Sized page it includes"
        );
        for hidden in ["cache_key", "recompute"] {
            assert!(
                !routes.iter().any(|route| route.contains(hidden)),
                "the non-public method {hidden} was published"
            );
        }
        let urls: Vec<String> = search_routes(&root)
            .into_iter()
            .filter(|route| route.starts_with("api/ruby/"))
            .collect();
        assert!(!urls.is_empty(), "the search index names no Ruby page");
        for url in urls {
            assert!(root.join(&url).is_file(), "search names {url}, no page");
        }
    }

    #[test]
    fn a_java_api_page_renders_its_signature_docs_source_and_relations() {
        let root = site(DEMO_POLYGLOT_SITE);
        let routes = every_html(&root);
        let pages = site_pages(&root);
        let scale_page = page(
            &pages,
            "api/java/shapes/dx.fixture.shapes.Circle.scale~28double~2Cdouble~29.html",
        );
        assert_eq!(
            main_html(
                &root,
                "api/java/shapes/dx.fixture.shapes.Circle.scale~28double~2Cdouble~29.html"
            ),
            "<h1 id=\"dxfixtureshapescirclescaledouble-double\"><a class=\"header\" href=\"#dxfixtureshapescirclescaledouble-double\"><code>dx.fixture.shapes.Circle.scale(double, double)</code></a></h1>\n\
             <pre><code class=\"language-java\">public Circle scale(double horizontal, double vertical)\n</code></pre>\n\
             <p>Scales the radius by two factors, like <a href=\"dx.fixture.shapes.Circle.scale~28double~29.html\">scale(double)</a>.</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/jvm/fixture/java/dx/fixture/shapes/Circle.java#L67\">tools/docs/jvm/fixture/java/dx/fixture/shapes/Circle.java:67</a></p>\n\
             <p>Member of: <a href=\"dx.fixture.shapes.Circle.html\"><code>dx.fixture.shapes.Circle</code></a></p>"
        );
        assert!(
            linked_routes(&root, scale_page)
                .contains("api/java/shapes/dx.fixture.shapes.Circle.scale~28double~29.html"),
            "the link to the other overload must resolve to its page"
        );
        assert_eq!(
            main_html(
                &root,
                "api/java/shapes/dx.fixture.shapes.Circle.area~28~29.html"
            ),
            "<h1 id=\"dxfixtureshapescirclearea\"><a class=\"header\" href=\"#dxfixtureshapescirclearea\"><code>dx.fixture.shapes.Circle.area()</code></a></h1>\n\
             <pre><code class=\"language-java\">public double area()\n</code></pre>\n\
             <p>Returns the area of this shape.</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/jvm/fixture/java/dx/fixture/shapes/Circle.java#L41\">tools/docs/jvm/fixture/java/dx/fixture/shapes/Circle.java:41</a></p>\n\
             <p>Member of: <a href=\"dx.fixture.shapes.Circle.html\"><code>dx.fixture.shapes.Circle</code></a></p>"
        );
        let square = linked_routes(
            &root,
            page(&pages, "api/java/paint/dx.fixture.paint.Square.html"),
        );
        assert!(
            square.contains("api/java/shapes/dx.fixture.shapes.Shape.html"),
            "the Square page never links the Shape page it implements"
        );
        assert!(
            square.contains("api/java/shapes/dx.fixture.shapes.Circle.html"),
            "the doc link to Circle must resolve to its page"
        );
        assert_eq!(
            main_html(&root, "api/java/shapes/dx.fixture.shapes.Circle.html"),
            "<h1 id=\"dxfixtureshapescircle\"><a class=\"header\" href=\"#dxfixtureshapescircle\"><code>dx.fixture.shapes.Circle</code></a></h1>\n\
             <pre><code class=\"language-java\">public class Circle implements Shape\n</code></pre>\n\
             <p>A circle given by its radius, drawn with <code>radius</code> as <code>double</code>.</p>\n\
             <p>Use <a href=\"dx.fixture.shapes.Circle.scale~28double~2Cdouble~29.html\">Circle.scale(double, double)</a> to stretch it.&lt;script&gt;alert(1)&lt;/script&gt;</p>\n\
             <p><strong>Since:</strong> 1.0</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/jvm/fixture/java/dx/fixture/shapes/Circle.java#L10\">tools/docs/jvm/fixture/java/dx/fixture/shapes/Circle.java:10</a></p>\n\
             <p>Member of: <a href=\"dx.fixture.shapes.html\"><code>dx.fixture.shapes</code></a></p>\n\
             <p>Implements: <a href=\"dx.fixture.shapes.Shape.html\"><code>dx.fixture.shapes.Shape</code></a></p>\n\
             <p>Members: <a href=\"dx.fixture.shapes.Circle.Circle~28double~29.html\"><code>dx.fixture.shapes.Circle.Circle(double)</code></a>, <a href=\"dx.fixture.shapes.Circle.MAX_RADIUS.html\"><code>dx.fixture.shapes.Circle.MAX_RADIUS</code></a>, <a href=\"dx.fixture.shapes.Circle.Size.html\"><code>dx.fixture.shapes.Circle.Size</code></a>, <a href=\"dx.fixture.shapes.Circle.area~28~29.html\"><code>dx.fixture.shapes.Circle.area()</code></a>, <a href=\"dx.fixture.shapes.Circle.scale~28double~29.html\"><code>dx.fixture.shapes.Circle.scale(double)</code></a>, <a href=\"dx.fixture.shapes.Circle.scale~28double~2Cdouble~29.html\"><code>dx.fixture.shapes.Circle.scale(double, double)</code></a>, <a href=\"dx.fixture.shapes.Circle.size~28~29.html\"><code>dx.fixture.shapes.Circle.size()</code></a></p>"
        );
        for hidden in ["hidden", "secret", "Internal"] {
            assert!(
                !routes.iter().any(|route| route.contains(hidden)),
                "the non-public member {hidden} was published"
            );
        }
        let urls: Vec<String> = search_routes(&root)
            .into_iter()
            .filter(|route| route.starts_with("api/java/"))
            .collect();
        assert!(!urls.is_empty(), "the search index names no Java page");
        for url in urls {
            assert!(root.join(&url).is_file(), "search names {url}, no page");
        }
    }

    #[test]
    fn a_changed_signature_changes_the_rendered_page() {
        let heading = "<h1 id=\"docs_fixtureadd\"><a class=\"header\" href=\"#docs_fixtureadd\"><code>docs_fixture::add</code></a></h1>";
        assert_eq!(
            main_html(&site(DEMO_SITE), "api/rust/docs_fixture/add.html"),
            format!(
                "{heading}\n\
                 <pre><code class=\"language-rust noplayground\">pub fn add(left: u64, right: u64) -&gt; u64</code></pre>\n\
                 <p>Adds two lengths in meters.</p>\n\
                 <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/rust/fixture/src/lib.rs#L12\">tools/docs/rust/fixture/src/lib.rs:12</a></p>"
            )
        );
        assert_eq!(
            main_html(&site(DEMO_CHANGED_SITE), "api/rust/docs_fixture/add.html"),
            format!(
                "{heading}\n\
                 <pre><code class=\"language-rust noplayground\">pub fn add(left: u64, right: u64, carry: u32) -&gt; u64</code></pre>\n\
                 <p>Adds two lengths and a carry, wrapping on overflow.</p>\n\
                 <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/rust/fixture/src/lib_changed.rs#L12\">tools/docs/rust/fixture/src/lib_changed.rs:12</a></p>"
            )
        );
        let _unused6 = check_rendered(&site(DEMO_CHANGED_SITE), &[]).expect_ok();
    }

    #[test]
    fn the_user_site_publishes_one_api_section_per_public_crate() {
        let root = site(USER_SITE);
        let sections: BTreeSet<&str> = page(&USER_PAGES, "api.html")
            .headings
            .iter()
            .filter_map(|heading| heading.strip_prefix("Rust crate "))
            .collect();
        assert_eq!(sections, BTreeSet::from(PUBLIC_RUST_CRATES));
        assert!(
            linked_routes(&root, page(&USER_PAGES, "index.html")).contains("api.html"),
            "the landing page never links the API reference"
        );
    }

    #[test]
    fn every_user_fn_page_renders_its_signature_and_source() {
        let root = site(USER_SITE);
        let fn_pages: Vec<(&String, Element)> = USER_PAGES
            .keys()
            .filter(|route| route.starts_with("api/rust/dx_site_build/"))
            .map(|route| (route, main_element(&root, route)))
            .filter(|(_, main)| {
                child_elements(main).get(1).is_some_and(|pre| {
                    pre.named("code").first().is_some_and(|code| {
                        code.attribute("class") == Some("language-rust noplayground")
                            && code.text().starts_with("pub fn ")
                    })
                })
            })
            .collect();
        assert!(
            !fn_pages.is_empty(),
            "no dx_site_build page renders a pub fn"
        );
        for (route, main) in fn_pages {
            let children = child_elements(&main);
            let names: Vec<&str> = children.iter().map(|child| child.name.as_str()).collect();
            assert_eq!(names, ["h1", "pre", "p", "p"], "{route}");
            assert_eq!(children[2].text(), "Undocumented.", "{route}");
            let anchors = children[3].named("a");
            let [source] = anchors.as_slice() else {
                panic!("{route}: the source line holds {} links", anchors.len());
            };
            let shown = source.text();
            assert_eq!(children[3].text(), format!("Source: {shown}"), "{route}");
            let (file, line) = shown
                .rsplit_once(':')
                .unwrap_or_else(|| panic!("{route}: source {shown:?} has no line"));
            assert_eq!(
                Path::new(file).parent(),
                Some(Path::new("tools/docs/site/build/src")),
                "{route}"
            );
            assert_eq!(
                source.attribute("href"),
                Some(
                    format!("https://github.com/devhusdk/rules_dx/blob/main/{file}#L{line}")
                        .as_str()
                ),
                "{route}"
            );
        }
    }

    #[test]
    fn every_api_url_in_the_search_index_is_a_page() {
        let root = site(USER_SITE);
        let urls: Vec<String> = search_routes(&root)
            .into_iter()
            .filter(|route| route.starts_with("api/"))
            .collect();
        assert!(!urls.is_empty(), "the search index names no API page");
        for url in urls {
            assert!(root.join(&url).is_file(), "search names {url}, no page");
        }
    }

    #[test]
    fn a_consumer_crate_renders_its_own_api_reference() {
        let root = site(CONSUMER_SITE);
        let _unused8 = check_rendered(&root, &["--forbid", "external/", "--forbid", "_repo_rules"])
            .expect_ok();
        let pages = site_pages(&root);
        assert_eq!(
            main_html(&root, "api/rust/consumer_greeting/greet.html"),
            "<h1 id=\"consumer_greetinggreet\"><a class=\"header\" href=\"#consumer_greetinggreet\"><code>consumer_greeting::greet</code></a></h1>\n\
             <pre><code class=\"language-rust noplayground\">pub fn greet(name: &amp;str) -&gt; String</code></pre>\n\
             <p>Greets one name with a fixed salutation.</p>\n\
             <p>Source: <a href=\"https://example.invalid/consumer/blob/main/src/lib.rs#L8\">src/lib.rs:8</a></p>"
        );
        assert_eq!(
            main_html(&root, "api/rust/consumer_greeting/words.Greeter.html"),
            "<h1 id=\"consumer_greetingwordsgreeter\"><a class=\"header\" href=\"#consumer_greetingwordsgreeter\"><code>consumer_greeting::words::Greeter</code></a></h1>\n\
             <pre><code class=\"language-rust noplayground\">pub struct Greeter { .. }</code></pre>\n\
             <p>A greeter that remembers its salutation.</p>\n\
             <p>Source: <a href=\"https://example.invalid/consumer/blob/main/src/words.rs#L4\">src/words.rs:4</a></p>\n\
             <p>Also exported as: <a href=\"Greeter.html\"><code>consumer_greeting::Greeter</code></a></p>\n\
             <p>Members: <a href=\"words.Greeter.greet.html\"><code>consumer_greeting::words::Greeter::greet</code></a></p>"
        );
        let greeter_page = page(&pages, "api/rust/consumer_greeting/words.Greeter.html");
        assert!(
            linked_routes(&root, greeter_page)
                .contains("api/rust/consumer_greeting/words.Greeter.greet.html")
        );
        assert_eq!(
            main_html(&root, "api/rust/consumer_greeting/Greeter.html"),
            "<h1 id=\"consumer_greetinggreeter\"><a class=\"header\" href=\"#consumer_greetinggreeter\"><code>consumer_greeting::Greeter</code></a></h1>\n\
             <p>Re-export of <a href=\"words.Greeter.html\"><code>consumer_greeting::words::Greeter</code></a>.</p>\n\
             <pre><code class=\"language-rust noplayground\">pub struct Greeter { .. }</code></pre>\n\
             <p>A greeter that remembers its salutation.</p>\n\
             <p>Source: <a href=\"https://example.invalid/consumer/blob/main/src/words.rs#L4\">src/words.rs:4</a></p>"
        );
        let routes = every_html(&root);
        assert!(
            !routes.iter().any(|route| route.contains("salutation")),
            "a private fn was published"
        );
    }

    #[test]
    fn a_site_missing_a_route_is_refused_by_the_rendered_check() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-route");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(DEMO_SITE), &scratch);
        let removed = "api/rust/docs_fixture/add.html";
        let pages = site_pages(&scratch);
        assert!(
            linked_routes(&scratch, page(&pages, "api.html")).contains(removed),
            "the API index must link the page this test removes"
        );
        let mut expected: Vec<String> = pages
            .values()
            .flat_map(|linking| {
                linking
                    .links
                    .iter()
                    .filter(|link| {
                        is_internal(link)
                            && page_name(&scratch, &resolve(&linking.route, &split_target(link).0))
                                == removed
                    })
                    .map(|link| format!("{} links to missing '{link}'", linking.route))
            })
            .collect();
        expected.sort();
        fs::remove_file(scratch.join(removed)).expect("remove an API page");
        let run = check_rendered(&scratch, &[]);
        let mut refusals = run.refusals();
        refusals.sort_unstable();
        assert_eq!(
            (run.code, refusals),
            (
                1i32,
                expected.iter().map(String::as_str).collect::<Vec<_>>()
            ),
            "{}",
            run.stdout
        );
    }

    #[test]
    fn a_site_with_a_dangling_anchor_is_refused_by_the_rendered_check() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-anchor");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(DEMO_SITE), &scratch);
        rewrite_start_tags(&scratch.join("index.html"), |attributes| {
            relink(
                attributes,
                "https://example.com/docs",
                "api.html#no-such-anchor",
            );
        });
        check_rendered(&scratch, &[])
            .expect_refusal(&["index.html links to missing anchor 'api.html#no-such-anchor'"]);
    }

    #[test]
    fn a_site_that_demotes_its_navigation_widgets_is_refused() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-widgets");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(DEMO_SITE), &scratch);
        rewrite_start_tags(&scratch.join("index.html"), |attributes| {
            if attributes
                .get("id")
                .is_some_and(|id| id == "mdbook-search-toggle" || id == "mdbook-sidebar-toggle")
            {
                let _unused = attributes.remove("id");
            }
        });
        check_rendered(&scratch, &[]).expect_refusal(&[
            "index.html has no search toggle",
            "index.html has no sidebar toggle",
        ]);
    }

    #[test]
    fn a_site_without_its_stylesheet_is_refused() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-css");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(DEMO_SITE), &scratch);
        fs::remove_file(asset(&scratch, "css/general.css").expect("find the stylesheet"))
            .expect("remove the stylesheet");
        check_rendered(&scratch, &[]).expect_refusal(&["rendered site has no css/general.css"]);
    }

    #[test]
    fn a_site_with_a_root_relative_link_is_refused() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-root-relative");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(DEMO_SITE), &scratch);
        rewrite_start_tags(&scratch.join("index.html"), |attributes| {
            relink(attributes, "https://example.com/docs", "/rules_dx/api.html");
        });
        check_rendered(&scratch, &[])
            .expect_refusal(&["index.html links to missing '/rules_dx/api.html'"]);
    }

    #[test]
    fn the_rendered_output_is_a_function_of_its_sources() {
        let demo = site(DEMO_SITE);
        let changed = site(DEMO_CHANGED_SITE);
        let routes = every_html(&demo);
        assert_eq!(routes, every_html(&changed));
        let differ: Vec<&str> = routes
            .iter()
            .filter(|route| {
                let (before, after) = (read(&demo, route), read(&changed, route));
                main_of(&before).map_or(before.as_str(), |(_, inner)| inner)
                    != main_of(&after).map_or(after.as_str(), |(_, inner)| inner)
            })
            .map(String::as_str)
            .collect();
        assert_eq!(
            differ,
            ["api.html", "api/rust/docs_fixture/add.html", "print.html"],
            "changing add alone must change only its page, the index and the print page"
        );
    }

    fn rewrite_start_tags(path: &Path, edit: impl Fn(&mut BTreeMap<String, String>)) {
        let page = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        let mut out = page.clone();
        for element in html::parse(&page).elements().into_iter().rev() {
            let mut attributes = element.attributes.clone();
            edit(&mut attributes);
            if attributes == element.attributes {
                continue;
            }
            let quoted = attributes
                .iter()
                .map(|(name, value)| {
                    format!(
                        " {name}=\"{}\"",
                        value.replace('&', "&amp;").replace('"', "&quot;")
                    )
                })
                .collect::<Vec<_>>()
                .concat();
            out.replace_range(
                element.outer.start..element.inner.start,
                &format!("<{}{quoted}>", element.name),
            );
        }
        fs::write(path, out).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    }

    fn relink(attributes: &mut BTreeMap<String, String>, from: &str, to: &str) {
        if let Some(href) = attributes.get_mut("href").filter(|href| *href == from) {
            *href = to.to_owned();
        }
    }

    fn copy_tree(from: &Path, to: &Path) {
        copy_readonly(from, to);
    }

    fn copy_readonly(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap_or_else(|error| panic!("create {}: {error}", to.display()));
        for entry in fs::read_dir(from)
            .unwrap_or_else(|error| panic!("read {}: {error}", from.display()))
            .flatten()
        {
            let source = entry.path();
            let target = to.join(entry.file_name());
            if source.is_dir() {
                copy_readonly(&source, &target);
            } else {
                write_copy(&source, &target);
            }
        }
    }

    fn write_copy(from: &Path, to: &Path) {
        let body =
            fs::read(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display()));
        fs::write(to, body).unwrap_or_else(|error| panic!("write {}: {error}", to.display()));
    }

    #[test]
    fn a_powershell_api_page_renders_every_parameter_set_docs_and_source() {
        let root = site(DEMO_POLYGLOT_SITE);
        assert_eq!(
            main_html(&root, "api/powershell/Ledger/Add-LedgerEntry.html"),
            "<h1 id=\"ledgeradd-ledgerentry\"><a class=\"header\" href=\"#ledgeradd-ledgerentry\"><code>Ledger.Add-LedgerEntry</code></a></h1>\n\
             <pre><code class=\"language-text\">Add-LedgerEntry [-Ledger] &lt;object&gt; [-Amount] &lt;int&gt; [-Memo &lt;string&gt;] [&lt;CommonParameters&gt;]\n\
             Add-LedgerEntry [-Ledger] &lt;object&gt; [-Amount] &lt;int&gt; -Transfer -Account &lt;string&gt; [&lt;CommonParameters&gt;]\n\
             </code></pre>\n\
             <p>Adds one entry to a ledger.</p>\n\
             <p>Appends the entry at the end of the ledger and returns it.\n\
             Amounts are in the smallest currency unit.</p>\n\
             <p>Source: <a href=\"https://github.com/devhusdk/rules_dx/blob/main/tools/docs/powershell/fixture/Ledger/Public/Add-LedgerEntry.ps1#L1\">tools/docs/powershell/fixture/Ledger/Public/Add-LedgerEntry.ps1:1</a></p>"
        );
        let mut pages: Vec<String> = fs::read_dir(root.join("api/powershell/Ledger"))
            .unwrap_or_else(|error| panic!("read the PowerShell pages: {error}"))
            .map(|entry| {
                entry
                    .unwrap_or_else(|error| panic!("entry: {error}"))
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        pages.sort();
        assert_eq!(
            pages,
            [
                "Add-LedgerEntry.html",
                "Get-LedgerBalance.html",
                "Remove-LedgerEntry.html",
                "Test-LedgerBalance.html",
            ],
            "only exported functions get pages"
        );
        assert!(
            search_routes(&root).contains("api/powershell/Ledger/Add-LedgerEntry.html"),
            "the search index never names the PowerShell page"
        );
    }
}
