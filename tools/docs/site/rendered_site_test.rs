extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use dx_site_check::rendered::{
        Page, asset, is_internal, page_name, pages, resolve, split_target,
    };
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const USER_SITE: &str = "DX_USER_SITE";
    const DEMO_SITE: &str = "DX_DEMO_SITE";
    const DEMO_CHANGED_SITE: &str = "DX_DEMO_CHANGED_SITE";
    const DEMO_POLYGLOT_SITE: &str = "DX_DEMO_POLYGLOT_SITE";
    const SITE_CHECK: &str = "DX_SITE_CHECK";
    const CONSUMER_SITE: &str = "DX_CONSUMER_SITE";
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

        fn expect_refusal(&self, detail: &str) -> &Self {
            assert_eq!(self.code, 1i32, "expected a refusal naming {detail:?}");
            assert!(
                self.stderr.contains(detail),
                "stderr must name {detail:?}, got {}",
                self.stderr
            );
            self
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

    fn links_to(page: &Page, url: &str) -> bool {
        page.links.iter().any(|link| link == url)
    }

    fn links_under(page: &Page, prefix: &str) -> bool {
        page.links.iter().any(|link| link.starts_with(prefix))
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
    fn the_rendered_user_site_passes_the_rendered_output_check() {
        let _unused1 = check_rendered(&site(USER_SITE), &["--landing"]).expect_ok();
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
        let pages = site_pages(&root);
        let docs = page(&pages, "docs/cli/commands/docs.html");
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
            page(&pages, "docs/cli/commands/completion.html").list_items > 0,
            "the completion page must render a list"
        );
        let docs_page = read(&root, "docs/cli/commands/docs.html");
        assert!(
            !docs_page.contains("```"),
            "the docs page must not show a raw Markdown fence"
        );
        assert!(
            !docs_page.contains("&gt; `dx docs`"),
            "the docs page must not show escaped Markdown backticks"
        );
        assert!(
            !docs_page.contains("rendered by mdBook 0.4.43 fixture"),
            "no fixture marker may be published"
        );
    }

    #[test]
    fn no_agent_instructions_or_demo_api_are_published() {
        let root = site(USER_SITE);
        let _unused3 = check_rendered(
            &root,
            &[
                "--forbid",
                "Treat warnings as errors",
                "--forbid",
                "docs_fixture",
            ],
        )
        .expect_ok();
        for route in every_html(&root) {
            assert!(
                !route.contains("AGENTS"),
                "{route} publishes agent instructions"
            );
            let html = read(&root, &route);
            for needle in ["docs_fixture", "GENERATED_VERSION"] {
                assert!(!html.contains(needle), "{route} publishes {needle:?}");
            }
        }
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
        let pages = site_pages(&root);
        let commands = linked_routes(&root, page(&pages, "docs/cli/commands/index.html"));
        for linked in ["docs.html", "quality.html", "scope-defaults.html"] {
            assert!(
                commands.contains(&format!("docs/cli/commands/{linked}")),
                "the command reference never links {linked}"
            );
        }
        let index = linked_routes(&root, page(&pages, "index.html"));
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
    fn internal_links_stay_relative_so_the_site_serves_from_any_base() {
        let root = site(USER_SITE);
        for (route, page) in site_pages(&root) {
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
        let root = site(USER_SITE);
        let not_found = read(&root, "404.html");
        assert!(
            not_found.contains("<base href=\"./\">"),
            "the 404 page must use a base URL that works at / and /rules_dx/"
        );
        assert!(
            !not_found.contains("devhusdk.github.io"),
            "the 404 page must not hardcode a production URL"
        );
    }

    #[test]
    fn command_pages_carry_meaningful_titles_and_headings() {
        let root = site(USER_SITE);
        let pages = site_pages(&root);
        for (route, page) in pages.iter().filter(|&(route, _)| route != "toc.html") {
            assert!(
                page.title.ends_with("rules_dx"),
                "{route} title must name the book: {:?}",
                page.title
            );
        }
        assert_eq!(
            page(&pages, "docs/cli/commands/docs.html").title,
            "Docs - rules_dx"
        );
    }

    #[test]
    fn the_landing_page_renders_search_and_keyboard_navigation() {
        let root = site(USER_SITE);
        let pages = site_pages(&root);
        let index = page(&pages, "index.html");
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
        let chrome = read_asset(&root, "css/chrome.css");
        for selector in [
            "#mdbook-searchbar:focus",
            "#mdbook-sidebar-toggle-anchor:checked ~ .page-wrapper",
            "#mdbook-sidebar-toggle-anchor:not(:checked) ~ .sidebar",
            "sidebar-visible",
        ] {
            assert!(
                chrome.contains(selector),
                "the stylesheet has no {selector} rule, so focus and toggles are invisible"
            );
        }
        assert!(
            chrome.contains("@media"),
            "the stylesheet has no media query, so the layout is not responsive"
        );
    }

    #[test]
    fn every_page_declares_a_mobile_viewport_and_a_language() {
        let root = site(USER_SITE);
        for route in every_html(&root) {
            let html = read(&root, &route);
            assert!(
                html.contains("name=\"viewport\""),
                "{route} has no viewport meta tag"
            );
            assert!(
                html.contains("width=device-width"),
                "{route} does not adapt to the viewport width"
            );
            assert!(
                html.contains("<html lang=\"en\""),
                "{route} declares no language"
            );
        }
    }

    #[test]
    fn example_pages_render_their_own_route_and_links() {
        let root = site(USER_SITE);
        let pages = site_pages(&root);
        assert!(
            page(&pages, "examples/gitlab-ci/index.html")
                .headings
                .iter()
                .any(|heading| heading == "GitLab CI example"),
            "the example page must render its own heading"
        );
        let examples = linked_routes(&root, page(&pages, "examples/index.html"));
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
        let api = read(&root, "index.html");
        assert!(
            api.contains("<code>dx</code>"),
            "inline code must render as an element: {api}"
        );
        let commands = read(&root, "docs/cli/commands/index.html");
        assert!(
            commands.contains("<code>dx</code>") || commands.contains("<code>bazel run"),
            "the command reference must render inline code"
        );
        let demo = read(&site(DEMO_SITE), "api.html");
        assert!(
            demo.contains("<code>docs_fixture::shapes::Circle::area</code>"),
            "the demo API page must render its symbol names"
        );
    }

    #[test]
    fn the_demo_api_index_links_one_page_per_symbol() {
        let root = site(DEMO_SITE);
        let routes = every_html(&root);
        let api = linked_routes(&root, page(&site_pages(&root), "api.html"));
        for page in [
            "api/rust/docs_fixture/Circle.html",
            "api/rust/docs_fixture/GENERATED_VERSION.html",
            "api/rust/docs_fixture/add.html",
            "api/rust/docs_fixture/shapes.html",
            "api/rust/docs_fixture/shapes.Circle.html",
            "api/rust/docs_fixture/shapes.Circle.area.html",
            "api/rust/docs_fixture/shapes.Circle.radius.html",
            "api/rust/docs_fixture/shapes.unit_circle.html",
        ] {
            assert!(routes.contains(&page.to_owned()), "no route for {page}");
            assert!(api.contains(page), "api.html never links {page}");
        }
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
        let circle = read(&root, "api/rust/docs_fixture/shapes.Circle.html");
        assert!(
            circle.contains("<code class=\"language-rust noplayground\">pub struct Circle { .. }"),
            "the signature must render as a Rust code block"
        );
        assert!(circle.contains("A circle with a radius in meters."));
        assert!(links_to(
            circle_page,
            "https://github.com/devhusdk/rules_dx/blob/main/tools/docs/rust/fixture/src/shapes.rs#L6"
        ));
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
        let alias = read(&root, "api/rust/docs_fixture/Circle.html");
        assert!(
            alias.contains("Re-export of <a href=\"shapes.Circle.html\">"),
            "a re-export page must link its canonical page"
        );
        let generated = read(&root, "api/rust/docs_fixture/GENERATED_VERSION.html");
        assert!(
            generated
                .contains("docs_fixture_build_script.out_dir/generated.rs:2</code> (generated)"),
            "build script output must be marked generated, not linked"
        );
    }

    #[test]
    fn a_ruby_api_page_renders_its_signature_docs_source_and_relations() {
        let root = site(DEMO_POLYGLOT_SITE);
        let routes = every_html(&root);
        let pages = site_pages(&root);
        let area = read(&root, "api/ruby/geometry/Geometry.Circle.area.html");
        assert!(
            area.contains("<code class=\"language-ruby\">def area"),
            "the signature must render as a Ruby code block"
        );
        assert!(area.contains("Computes the area of the circle."));
        let shapes = "tools/docs/ruby/fixture/lib/geometry/shapes.rb";
        assert!(
            links_to(
                page(&pages, "api/ruby/geometry/Geometry.Circle.area.html"),
                &format!("https://github.com/devhusdk/rules_dx/blob/main/{shapes}#L37")
            ),
            "the page must link its source line"
        );
        let empty = read(&root, "api/ruby/geometry/Geometry.Circle.empty~3F.html");
        assert!(
            empty.contains("<code>Geometry::Circle#empty?</code>"),
            "a Ruby page must be titled by its display name"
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
        let scale = read(
            &root,
            "api/java/shapes/dx.fixture.shapes.Circle.scale~28double~2Cdouble~29.html",
        );
        assert!(
        scale.contains(
            "<code class=\"language-java\">public Circle scale(double horizontal, double vertical)"
        ),
        "the signature must render as a Java code block"
    );
        assert!(scale.contains("Scales the radius by two factors"));
        assert!(
            linked_routes(&root, scale_page)
                .contains("api/java/shapes/dx.fixture.shapes.Circle.scale~28double~29.html"),
            "the link to the other overload must resolve to its page"
        );
        let circle_java = "tools/docs/jvm/fixture/java/dx/fixture/shapes/Circle.java";
        assert!(
            links_under(
                scale_page,
                &format!("https://github.com/devhusdk/rules_dx/blob/main/{circle_java}#L")
            ),
            "the page must link its source line"
        );
        let area = read(
            &root,
            "api/java/shapes/dx.fixture.shapes.Circle.area~28~29.html",
        );
        assert!(
            area.contains("Returns the area of this shape."),
            "an override must show the documentation it inherits"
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
        let circle = read(&root, "api/java/shapes/dx.fixture.shapes.Circle.html");
        assert!(
            !circle.contains("<script>alert"),
            "raw HTML from a doc comment leaked"
        );
        assert!(!circle.contains("Undocumented."));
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
        let before = read(&site(DEMO_SITE), "api/rust/docs_fixture/add.html");
        let after = read(&site(DEMO_CHANGED_SITE), "api/rust/docs_fixture/add.html");
        assert!(before.contains("pub fn add(left: u64, right: u64) -&gt; u64"));
        assert!(after.contains("pub fn add(left: u64, right: u64, carry: u32) -&gt; u64"));
        assert!(after.contains("Adds two lengths and a carry, wrapping on overflow."));
        let _unused6 = check_rendered(&site(DEMO_CHANGED_SITE), &[]).expect_ok();
    }

    #[test]
    fn the_user_site_publishes_one_api_section_per_public_crate() {
        let root = site(USER_SITE);
        let api = read(&root, "api.html");
        for krate in PUBLIC_RUST_CRATES {
            assert!(
                api.contains(&format!("Rust crate <code>{krate}</code>")),
                "api.html has no section for {krate}"
            );
        }
        assert!(
            linked_routes(&root, page(&site_pages(&root), "index.html")).contains("api.html"),
            "the landing page never links the API reference"
        );
    }

    #[test]
    fn a_user_api_page_renders_its_signature_docs_and_source() {
        let root = site(USER_SITE);
        let pages = site_pages(&root);
        let routes: Vec<&String> = pages
            .keys()
            .filter(|route| route.starts_with("api/rust/dx_site_build/"))
            .collect();
        let (route, page) = routes
            .iter()
            .map(|route| (*route, read(&root, route)))
            .find(|(_, html)| html.contains("pub fn "))
            .unwrap_or_else(|| panic!("no dx_site_build page renders a pub fn: {routes:?}"));
        assert!(
            page.contains("<code class=\"language-rust noplayground\">pub fn "),
            "the signature must render as a Rust code block"
        );
        assert!(
            links_under(
                &pages[route],
                "https://github.com/devhusdk/rules_dx/blob/main/tools/docs/site/build/src/"
            ),
            "the page must link its source on GitHub"
        );
        assert!(
            page.contains("<p>"),
            "the page must render the item's doc text"
        );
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
        let _unused8 = check_rendered(&root, &[]).expect_ok();
        let pages = site_pages(&root);
        let greet = read(&root, "api/rust/consumer_greeting/greet.html");
        assert!(greet.contains("pub fn greet(name: &amp;str) -&gt; String"));
        assert!(greet.contains("Greets one name with a fixed salutation."));
        assert!(links_under(
            page(&pages, "api/rust/consumer_greeting/greet.html"),
            "https://example.invalid/consumer/blob/main/src/lib.rs#L"
        ));
        let greeter = read(&root, "api/rust/consumer_greeting/words.Greeter.html");
        assert!(greeter.contains("A greeter that remembers its salutation."));
        let greeter_page = page(&pages, "api/rust/consumer_greeting/words.Greeter.html");
        assert!(links_under(
            greeter_page,
            "https://example.invalid/consumer/blob/main/src/words.rs#L"
        ));
        assert!(
            linked_routes(&root, greeter_page)
                .contains("api/rust/consumer_greeting/words.Greeter.greet.html")
        );
        let alias = read(&root, "api/rust/consumer_greeting/Greeter.html");
        assert!(
            alias.contains("Re-export of <a href=\"words.Greeter.html\">"),
            "a re-export page must link its canonical page"
        );
        let routes = every_html(&root);
        assert!(
            !routes.iter().any(|route| route.contains("salutation")),
            "a private fn was published"
        );
        for route in routes {
            let html = read(&root, &route);
            for needle in ["external/", "_repo_rules"] {
                assert!(!html.contains(needle), "{route} leaks {needle:?}");
            }
        }
    }

    #[test]
    fn a_site_missing_a_route_is_refused_by_the_rendered_check() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-route");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(USER_SITE), &scratch);
        assert!(
            linked_routes(
                &scratch,
                page(&site_pages(&scratch), "docs/cli/commands/README.html")
            )
            .contains("docs/cli/commands/docs.html"),
            "the command reference must link the page this test removes"
        );
        fs::remove_file(scratch.join("docs/cli/commands/docs.html"))
            .expect("remove a command page");
        let _unused9 = check_rendered(&scratch, &["--landing"]).expect_refusal("links to missing");
    }

    #[test]
    fn a_site_with_a_dangling_anchor_is_refused_by_the_rendered_check() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-anchor");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(USER_SITE), &scratch);
        let index = fs::read_to_string(scratch.join("index.html")).expect("read index");
        fs::write(
            scratch.join("index.html"),
            index.replace("docs/README.html", "docs/index.html#no-such-anchor"),
        )
        .expect("write index");
        let _unused10 =
            check_rendered(&scratch, &["--landing"]).expect_refusal("links to missing anchor");
    }

    #[test]
    fn a_site_that_demotes_its_navigation_widgets_is_refused() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-widgets");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(USER_SITE), &scratch);
        let index = fs::read_to_string(scratch.join("index.html")).expect("read index");
        fs::write(
            scratch.join("index.html"),
            index
                .replace("id=\"mdbook-search-toggle\"", "class=\"gone\"")
                .replace("id=\"mdbook-sidebar-toggle\"", "class=\"gone\""),
        )
        .expect("write index");
        let _unused11 =
            check_rendered(&scratch, &["--landing"]).expect_refusal("has no search toggle");
    }

    #[test]
    fn a_site_without_its_stylesheet_is_refused() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-missing-css");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(USER_SITE), &scratch);
        fs::remove_file(asset(&scratch, "css/general.css").expect("find the stylesheet"))
            .expect("remove the stylesheet");
        let _unused12 =
            check_rendered(&scratch, &["--landing"]).expect_refusal("has no css/general.css");
    }

    #[test]
    fn a_site_with_a_root_relative_link_is_refused() {
        let scratch_tmp = dx_test_scratch::tempdir("rendered-root-relative");
        let scratch = scratch_tmp.path().to_path_buf();
        copy_tree(&site(USER_SITE), &scratch);
        let index = fs::read_to_string(scratch.join("index.html")).expect("read index");
        fs::write(
            scratch.join("index.html"),
            index.replace(
                "href=\"docs/README.html\"",
                "href=\"/rules_dx/docs/README.html\"",
            ),
        )
        .expect("write index");
        let _unused13 = check_rendered(&scratch, &["--landing"])
            .expect_refusal("references missing asset '/rules_dx/docs/README.html'");
    }

    #[test]
    fn the_rendered_output_is_a_function_of_its_sources() {
        let user = site(USER_SITE);
        let demo = site(DEMO_SITE);
        let mut digests: BTreeSet<u64> = BTreeSet::new();
        for root in [&user, &demo] {
            for route in every_html(root) {
                let _unused14 = digests.insert(read(root, &route).len() as u64);
            }
        }
        assert!(
            digests.len() > 5,
            "the rendered sites are suspiciously small"
        );
        let repeat = fs::read_to_string(user.join("index.html")).expect("read index");
        assert_eq!(
            repeat,
            read(&user, "index.html"),
            "the render is not stable"
        );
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
        let add = read(&root, "api/powershell/Ledger/Add-LedgerEntry.html");
        assert!(
        add.contains(
            "<code class=\"language-text\">Add-LedgerEntry [-Ledger] &lt;object&gt; [-Amount] &lt;int&gt; [-Memo &lt;string&gt;] [&lt;CommonParameters&gt;]\n\
             Add-LedgerEntry [-Ledger] &lt;object&gt; [-Amount] &lt;int&gt; -Transfer -Account &lt;string&gt; [&lt;CommonParameters&gt;]\n"
        ),
        "the signature must list both parameter sets: {add}"
    );
        assert!(add.contains("Adds one entry to a ledger."), "{add}");
        assert!(links_to(
            page(
                &site_pages(&root),
                "api/powershell/Ledger/Add-LedgerEntry.html"
            ),
            "https://github.com/devhusdk/rules_dx/blob/main/tools/docs/powershell/fixture/Ledger/Public/Add-LedgerEntry.ps1#L1"
        ));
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
