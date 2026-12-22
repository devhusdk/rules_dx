extern crate alloc;

#[cfg(test)]
mod preview_server;

#[cfg(test)]
mod tests {
    use super::preview_server::{Server, firefox_binary, search_query, user_site};
    use alloc::collections::BTreeSet;
    use core::ops::Deref;
    use core::ops::DerefMut;
    use dx_site_browser::{Browser, wait_for};
    use std::path::Path;

    const DESKTOP: (u64, u64) = (1280, 900);
    const PHONE: (u64, u64) = (390, 780);
    const WIDE: (u64, u64) = (1600, 1000);

    struct ProfiledBrowser {
        _profile: dx_test_scratch::TempDir,
        browser: Browser,
    }

    impl Deref for ProfiledBrowser {
        type Target = Browser;
        fn deref(&self) -> &Browser {
            &self.browser
        }
    }

    impl DerefMut for ProfiledBrowser {
        fn deref_mut(&mut self) -> &mut Browser {
            &mut self.browser
        }
    }

    fn browser_at(base: &str) -> ProfiledBrowser {
        let profile = dx_test_scratch::tempdir("firefox-profile");
        let browser = Browser::start(&firefox_binary(), profile.path(), dx_test_wait::time_left())
            .unwrap_or_else(|error| panic!("start Firefox for the {base} base: {error}"));
        ProfiledBrowser {
            browser,
            _profile: profile,
        }
    }

    fn sidebar_routes(browser: &mut Browser) -> Vec<String> {
        let links = browser
            .script(
                "return Array.from(document.querySelectorAll('#mdbook-sidebar a'))\
             .map(function (a) { return a.getAttribute('href'); })",
            )
            .expect("sidebar routes");
        links
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .filter(|href| {
                        Path::new(href)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
                    })
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_site_navigates_searches_and_reaches_every_command_page_in_a_browser() {
        let server = Server::start(user_site(), "");
        let mut browser = browser_at("root");
        browser
            .set_viewport(DESKTOP.0, DESKTOP.1)
            .expect("size the viewport");
        browser
            .navigate(&server.url("/"))
            .expect("load the landing page");

        assert_eq!(
            browser.text("return document.title").expect("a title"),
            "rules_dx - rules_dx"
        );
        assert_eq!(
        browser
            .text("return document.querySelector('main h1, #mdbook-content h1').textContent.trim()")
            .expect("the landing heading"),
        "rules_dx"
    );
        assert!(
            browser
                .count("return document.querySelectorAll('#mdbook-sidebar a').length")
                .expect("sidebar links")
                >= 30,
            "the sidebar must list the whole book"
        );

        let sidebar = sidebar_routes(&mut browser);
        assert!(
            sidebar.len() >= 30,
            "the sidebar names {} rendered pages",
            sidebar.len()
        );
        let mut groups = BTreeSet::new();
        let routes: Vec<String> = sidebar
            .into_iter()
            .filter(|route| match route.strip_prefix("api/") {
                Some(rest) => {
                    groups.insert(rest.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned())
                }
                None => true,
            })
            .collect();

        for route in &routes {
            browser
                .navigate(&server.url(&format!("/{route}")))
                .expect("load every route");
            let title = browser.text("return document.title").expect("a page title");
            assert!(!title.is_empty(), "{route} rendered no title");
            let broken = browser.count("return document.querySelectorAll('img[src=\"\"]').length");
            assert_eq!(
                broken.unwrap_or_default(),
                0,
                "{route} has an empty image source"
            );
        }

        browser
            .navigate(&server.url("/"))
            .expect("return to the landing page");
        search_query(&mut browser, "scope");
        assert!(
            browser
                .text("return document.querySelector('#mdbook-searchresults-header').textContent")
                .expect("the search summary")
                .contains("scope"),
            "the search summary must name the query"
        );
        let first = browser
            .text("return document.querySelector('#mdbook-searchresults a').getAttribute('href')")
            .expect("the first result");
        let route = first.split(['?', '#']).next().unwrap_or_default();
        assert!(
            Path::new(route)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("html")),
            "a search hit must link a page: {first}"
        );
        browser
            .navigate(&server.url(&format!("/{first}")))
            .expect("follow the search hit");
        assert!(
            browser
                .truthy("return document.querySelector('h1') !== null")
                .expect("a heading"),
            "a search hit must render a page"
        );
    }

    #[test]
    fn a_search_shows_the_right_page_among_the_first_five_results() {
        let server = Server::start(user_site(), "");
        let mut browser = browser_at("search");
        for (term, page) in [
            ("lint", "docs/cli/commands/quality.html"),
            ("coverage", "docs/cli/commands/build-test-coverage.html"),
            ("rust_library", "api/rust/rust_library.html"),
        ] {
            browser
                .navigate(&server.url("/"))
                .expect("load the landing page");
            search_query(&mut browser, term);
            let results = browser
                .script(
                    "return Array.from(document.querySelectorAll('#mdbook-searchresults li a'))\
                     .slice(0, 5).map(function (a) { return a.getAttribute('href'); })",
                )
                .expect("the search results");
            let found = results.as_array().is_some_and(|links| {
                links
                    .iter()
                    .filter_map(|link| link.as_str())
                    .any(|link| link.split(['?', '#']).next() == Some(page))
            });
            assert!(found, "searching for {term} hides {page}: {results}");
        }
    }

    #[test]
    fn the_sidebar_folds_the_rules_under_their_language() {
        let server = Server::start(user_site(), "");
        let mut browser = browser_at("folded sidebar");
        for (route, shown) in [("/", false), ("/api/rust.html", true)] {
            browser
                .navigate(&server.url(route))
                .expect("load the page");
            let visible = browser
                .truthy(
                    "return Array.from(document.querySelectorAll('#mdbook-sidebar a'))\
                     .filter(function (a) { return a.pathname.endsWith('/api/rust/rust_library.html'); })\
                     .some(function (a) { return a.offsetParent !== null; })",
                )
                .expect("the rust_library sidebar link");
            assert_eq!(visible, shown, "{route}");
        }
    }

    #[test]
    fn the_root_base_answers_keys_missing_pages_and_the_sidebar_toggle() {
        let server = Server::start(user_site(), "");
        let mut browser = browser_at("root");
        keyboard_navigation_walks_the_book_forward_and_back(&server, &mut browser);
        the_browser_reports_a_page_it_cannot_load(&server, &mut browser);
        the_sidebar_toggle_hides_the_navigation_and_focus_is_visible(&server, &mut browser);
    }

    fn keyboard_navigation_walks_the_book_forward_and_back(server: &Server, browser: &mut Browser) {
        browser
            .set_viewport(DESKTOP.0, DESKTOP.1)
            .expect("size the viewport");
        browser
            .navigate(&server.url("/index.html"))
            .expect("load the landing page");

        let landing = browser
            .text("return location.pathname")
            .expect("the landing path");
        assert_eq!(landing, "/index.html");
        browser.press("\u{e014}").expect("press the right arrow");
        assert!(
            wait_for(
                browser,
                "return location.pathname !== '/index.html' && document.readyState === 'complete';",
            )
            .expect("poll the next page"),
            "the right arrow must open the next page"
        );
        browser.press("\u{e012}").expect("press the left arrow");
        assert!(
            wait_for(
                browser,
                "return location.pathname === '/index.html' && document.readyState === 'complete';",
            )
            .expect("poll the landing page"),
            "the left arrow must return to the landing page"
        );
        browser.press("/").expect("press the slash key");
        assert!(
        wait_for(
            browser,
            "return document.activeElement && document.activeElement.id === 'mdbook-searchbar';",
        )
        .expect("poll the focus"),
        "the slash key must focus the search bar"
    );
    }

    fn the_browser_reports_a_page_it_cannot_load(server: &Server, browser: &mut Browser) {
        browser
            .navigate(&server.url("/no-such-page.html"))
            .expect("request a missing page");
        let text = browser
            .text("return document.body.textContent")
            .expect("the 404 body");
        assert!(
            text.contains("Not Found"),
            "an unknown route must render the server's refusal: {text}"
        );
    }

    fn the_sidebar_toggle_hides_the_navigation_and_focus_is_visible(
        server: &Server,
        browser: &mut Browser,
    ) {
        browser
            .set_viewport(DESKTOP.0, DESKTOP.1)
            .expect("size the viewport");
        browser
            .navigate(&server.url("/"))
            .expect("load the landing page");

        let shown = browser
            .text("return getComputedStyle(document.getElementById('mdbook-sidebar')).display")
            .expect("the sidebar display");
        assert_ne!(shown, "none", "the sidebar must start open");
        assert!(
        browser
            .truthy(
                "return document.getElementById('mdbook-sidebar').getBoundingClientRect().right > 0"
            )
            .expect("the open sidebar box"),
        "the sidebar must start on screen"
    );
        let _unused1 = browser
            .script("document.getElementById('mdbook-sidebar-toggle').click(); return 1")
            .expect("toggle the sidebar");
        assert!(
        wait_for(
            browser,
            "return document.getElementById('mdbook-sidebar').getAttribute('aria-hidden') === 'true'",
        )
        .expect("poll the hidden sidebar"),
        "the toggle must mark the navigation hidden"
    );
        assert!(
        wait_for(
            browser,
            "return document.getElementById('mdbook-sidebar').getBoundingClientRect().right <= 0",
        )
        .expect("poll the hidden sidebar box"),
        "the toggle must move the navigation off screen"
    );

        let contrast = browser
            .text("return getComputedStyle(document.body).getPropertyValue('--fg').trim()")
            .expect("the body foreground");
        assert!(
            !contrast.is_empty(),
            "the stylesheet must define the body foreground"
        );
        assert!(
        browser
            .truthy(
                "return Array.from(document.styleSheets).some(function (sheet) {\
                   try { return Array.from(sheet.cssRules).some(function (rule) {\
                     return rule.cssText.indexOf(':focus') >= 0; }); } catch (error) { return false; }\
                 });",
            )
            .expect("the focus rule"),
        "the stylesheet must style keyboard focus"
    );
    }

    #[test]
    fn the_subdirectory_base_works_on_desktop_wide_and_phone_viewports() {
        let server = Server::start(user_site(), "rules_dx");
        let mut browser = browser_at("subdirectory");
        the_same_build_works_from_the_project_subdirectory_base(&server, &mut browser);
        a_wide_viewport_shows_the_navigation_and_the_search_bar(&server, &mut browser);
        a_phone_sized_viewport_collapses_the_navigation(&server, &mut browser);
    }

    fn the_same_build_works_from_the_project_subdirectory_base(
        server: &Server,
        browser: &mut Browser,
    ) {
        browser
            .set_viewport(DESKTOP.0, DESKTOP.1)
            .expect("size the viewport");
        browser
            .navigate(&server.url("/rules_dx/"))
            .expect("load the landing page");

        assert_eq!(
            browser.text("return document.title").expect("a title"),
            "rules_dx - rules_dx"
        );
        let stylesheet = browser
        .truthy(
            "return Array.from(document.styleSheets).some(function (sheet) {\
               try { return Array.from(sheet.cssRules).length > 0; } catch (error) { return false; }\
             });",
        )
        .expect("the loaded stylesheet");
        assert!(stylesheet, "the stylesheet must load from /rules_dx/");

        browser
            .navigate(&server.url("/rules_dx/docs/cli/commands/docs.html"))
            .expect("load a nested page from the subdirectory base");
        assert_eq!(
            browser
                .text("return document.title")
                .expect("a nested title"),
            "Docs - rules_dx"
        );
        assert!(
            browser
                .truthy("return getComputedStyle(document.querySelector('pre code')).color !== ''")
                .expect("a highlighted code block"),
            "the nested page must render highlighted code"
        );
        search_query(browser, "build");
        let first = browser
            .text("return document.querySelector('#mdbook-searchresults a').getAttribute('href')")
            .expect("the first result");
        assert!(
            first.contains("../../"),
            "a search hit on a nested page must stay inside the base: {first}"
        );
    }

    fn a_wide_viewport_shows_the_navigation_and_the_search_bar(
        server: &Server,
        browser: &mut Browser,
    ) {
        browser
            .set_viewport(WIDE.0, WIDE.1)
            .expect("size the viewport");
        browser
            .navigate(&server.url("/rules_dx/"))
            .expect("load the landing page");

        assert_ne!(
            browser
                .text("return getComputedStyle(document.getElementById('mdbook-sidebar')).display")
                .expect("the wide sidebar display"),
            "none",
            "a wide viewport must show the navigation"
        );
        assert_ne!(
            browser
                .text(
                    "return getComputedStyle(document.getElementById('mdbook-searchbar')).display"
                )
                .expect("the search bar display"),
            "none",
            "a wide viewport must show the search bar"
        );
        let overflow = browser
            .count("return document.documentElement.scrollWidth > window.innerWidth + 2 ? 1 : 0");
        assert_eq!(
            overflow.unwrap_or_default(),
            0,
            "a wide layout must not scroll sideways"
        );
    }

    fn a_phone_sized_viewport_collapses_the_navigation(server: &Server, browser: &mut Browser) {
        browser
            .set_viewport(PHONE.0, PHONE.1)
            .expect("size the viewport");
        browser
            .navigate(&server.url("/rules_dx/"))
            .expect("load the landing page");

        let width = browser
            .text("return String(window.innerWidth)")
            .expect("the viewport width");
        assert!(
            width.parse::<u64>().is_ok_and(|value| value <= 500),
            "the phone viewport reports {width} CSS pixels"
        );
        assert_ne!(
        browser
            .text(
                "return getComputedStyle(document.getElementById('mdbook-sidebar-toggle')).display"
            )
            .expect("the toggle display"),
        "none",
        "a phone must still be able to open the navigation"
    );
        let _unused2 = browser
            .script("document.getElementById('mdbook-sidebar-toggle').click(); return 1")
            .expect("open the navigation on a phone");
        assert!(
        wait_for(
            browser,
            "return getComputedStyle(document.getElementById('mdbook-sidebar')).display !== 'none'",
        )
        .expect("poll the phone sidebar display"),
        "the toggle must open the navigation on a phone"
    );
        let overflow = browser
            .count("return document.documentElement.scrollWidth > window.innerWidth + 2 ? 1 : 0");
        assert_eq!(
            overflow.unwrap_or_default(),
            0,
            "the phone layout must not scroll sideways"
        );
    }
}
