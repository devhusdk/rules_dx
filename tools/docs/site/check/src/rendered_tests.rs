use dx_test_scratch::write_file;
use std::fs;
use std::path::Path;

use super::{
    AssetError, Page, Rendered, RenderedFinding, asset, broken_links, check_rendered,
    decode_fragment, first_publisher, is_internal, pages, resolve, route_report, split_target,
    usage,
};
use documentation_ir::tool::PathIoError;

const PAGE: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<title>Page - rules_dx</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="../css/general.css">
</head>
<body>
<nav id="sidebar"></nav>
<main>
<h1 id="page"><a class="header" href="#page">Page</a></h1>
<h2 id="usage"><a class="header" href="#usage">Usage</a></h2>
<ul><li><a href="index.html">Home</a></li></ul>
<table><tr><td>cell</td></tr></table>
<pre><code class="language-sh">bazel build //...
</code></pre>
<p><a href="nested/deep.html#usage">deep</a> <a href="https://example.com">out</a></p>
</main>
<script src="../book.js"></script>
</body>
</html>
"##;

const HOME: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<title>rules_dx</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
</head>
<body>
<nav id="sidebar"></nav>
<a href="#" id="sidebar-toggle-anchor"></a>
<a href="#" id="mdbook-sidebar-toggle" class="sidebar-toggle"></a>
<a href="#mdbook-searchbar" id="mdbook-search-toggle" class="search-toggle"></a>
<main>
<h1 id="rules_dx"><a class="header" href="#rules_dx">rules_dx</a></h1>
<ul><li><a href="page.html">Page</a></li></ul>
<pre><code class="language-sh">dx --help
</code></pre>
</main>
<script src="book.js"></script>
</body>
</html>
"##;

const DEEP: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<title>Deep - rules_dx</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="../../css/general.css">
</head>
<body>
<nav id="sidebar"></nav>
<main>
<h1 id="deep"><a class="header" href="#deep">Deep</a></h1>
<h2 id="usage"><a class="header" href="#usage">Usage</a></h2>
<ul><li><a href="../index.html">Home</a></li></ul>
</main>
<script src="../../book.js"></script>
</body>
</html>
"##;

fn site(name: &str) -> dx_test_scratch::TempDir {
    let guard = dx_test_scratch::tempdir(name);
    let dir = guard.path();
    write_file(dir, "index.html", HOME);
    write_file(dir, "page.html", PAGE);
    write_file(dir, "nested/deep.html", DEEP);
    write_file(dir, "print.html", HOME);
    write_file(dir, "css/general.css", "body {}\n");
    write_file(dir, "book.js", "// nav\n");
    write_file(
        dir,
        "searchindex.js",
        "window.search = {\"doc_urls\":[\"index.html#rules_dx\"]};\n",
    );
    guard
}

#[test]
fn a_page_reads_its_elements_not_markup_in_scripts_or_data_attributes() {
    let guard = dx_test_scratch::tempdir("rendered-elements");
    let dir = guard.path();
    write_file(
        dir,
        "index.html",
        "<html><head><title>A &amp; B</title></head><body>\
         <ul><li class=\"chapter-item\"><a data-href=\"no.html\" href=\"yes.html\" data-id=\"no\" id=\"yes\">A</a></li></ul>\
         <script>let link = '<a href=\"ghost.html\" id=\"ghost\">';</script></body></html>",
    );
    let found = pages(dir).expect("read the pages");
    assert_eq!(
        found,
        [Page {
            ids: vec!["yes".to_owned()],
            links: vec!["yes.html".to_owned()],
            list_items: 1,
            route: "index.html".to_owned(),
            title: "A & B".to_owned(),
            ..Page::default()
        }]
    );
}

fn joined(findings: &[RenderedFinding]) -> String {
    let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
    lines.join("\n")
}

fn rendered(dir: &Path) -> Rendered {
    Rendered {
        landing: true,
        root: dir.to_path_buf(),
    }
}

#[test]
fn a_complete_rendered_site_holds_together() {
    let guard = site("rendered-ok");
    let dir = guard.path();
    let findings = check_rendered(&rendered(dir), &[]);
    assert!(
        findings.is_empty(),
        "{}\n{}",
        joined(&findings),
        route_report(&rendered(dir))
    );
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

#[test]
fn every_page_is_found_and_parsed() {
    let guard = site("rendered-pages");
    let dir = guard.path();
    let found = pages(dir).expect("read the pages");
    let routes: Vec<&str> = found.iter().map(|page| page.route.as_str()).collect();
    assert_eq!(
        routes,
        vec!["index.html", "nested/deep.html", "page.html", "print.html"]
    );
    let page = found.iter().find(|page| page.route == "page.html").unwrap();
    assert_eq!(page.title, "Page - rules_dx", "{page:?}");
    assert_eq!(
        page.viewport.as_deref(),
        Some("width=device-width, initial-scale=1"),
        "{page:?}"
    );
    assert_eq!(page.lang.as_deref(), Some("en"), "{page:?}");
    assert_eq!(page.base, None, "{page:?}");
    assert!(page.has_nav, "{page:?}");
    assert_eq!(page.list_items, 1, "{page:?}");
    assert_eq!(page.tables, 1, "{page:?}");
    assert_eq!(page.code_blocks, 1, "{page:?}");
    assert_eq!(page.highlighted, 1, "{page:?}");
    assert_eq!(page.headings, vec!["Page", "Usage"], "{page:?}");
    assert_eq!(page.ids, ["sidebar", "page", "usage"], "{page:?}");
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

type BreakSite = Box<dyn Fn(&Path)>;

#[test]
fn each_broken_site_reports_exactly_its_findings() {
    let remove =
        |file: &'static str| move |dir: &Path| fs::remove_file(dir.join(file)).expect(file);
    let page = |from: &'static str, to: &'static str| {
        move |dir: &Path| write_file(dir, "page.html", &PAGE.replace(from, to))
    };
    let landing =
        |edit: fn(&str) -> String| move |dir: &Path| write_file(dir, "index.html", &edit(HOME));
    let cases: Vec<(&str, BreakSite, &[&str])> = vec![
        ("rendered-asset", Box::new(remove("book.js")), &[]),
        ("rendered-search", Box::new(remove("searchindex.js")), &[]),
        ("rendered-index", Box::new(remove("index.html")), &[]),
        (
            "rendered-link",
            Box::new(page("href=\"index.html\"", "href=\"gone.html\"")),
            &[],
        ),
        (
            "rendered-anchor",
            Box::new(page(
                "href=\"nested/deep.html#usage\"",
                "href=\"nested/deep.html#nope\"",
            )),
            &[],
        ),
        (
            "rendered-css",
            Box::new(page(
                "href=\"../css/general.css\"",
                "href=\"../css/absent.css\"",
            )),
            &[],
        ),
        (
            "rendered-title",
            Box::new(|dir: &Path| {
                write_file(
                    dir,
                    "page.html",
                    r#"<!DOCTYPE html><html lang="en"><head></head><body><nav></nav><main><p>x</p></main></body></html>"#,
                );
            }),
            &[],
        ),
        (
            "rendered-forbid",
            Box::new(|_: &Path| {}),
            &["sidebar-toggle-anchor"],
        ),
        (
            "rendered-widgets",
            Box::new(landing(|home| {
                home.replace("id=\"sidebar-toggle-anchor\"", "class=\"gone\"")
                    .replace("id=\"mdbook-sidebar-toggle\"", "class=\"gone\"")
                    .replace("id=\"mdbook-search-toggle\"", "class=\"gone\"")
            })),
            &[],
        ),
        (
            "rendered-code",
            Box::new(landing(|home| {
                home.replace(
                    "<pre><code class=\"language-sh\">dx --help\n</code></pre>",
                    "",
                )
            })),
            &[],
        ),
    ];
    let actual: Vec<(&str, String)> = cases
        .iter()
        .map(|&(name, ref break_site, forbid)| {
            let guard = site(name);
            let dir = guard.path();
            break_site(dir);
            let forbid: Vec<String> = forbid.iter().map(|&needle| needle.to_owned()).collect();
            let report = joined(&check_rendered(&rendered(dir), &forbid));
            fs::remove_dir_all(dir).expect("remove the rendered site");
            (name, report)
        })
        .collect();
    let expected = [
        ("rendered-asset", "rendered site has no book.js"),
        ("rendered-search", "rendered site has no searchindex.js"),
        (
            "rendered-index",
            "rendered site has no index.html at its root",
        ),
        ("rendered-link", "page.html links to missing 'gone.html'"),
        (
            "rendered-anchor",
            "page.html links to missing anchor 'nested/deep.html#nope'",
        ),
        (
            "rendered-css",
            "page.html references missing asset '../css/absent.css'",
        ),
        (
            "rendered-title",
            "page.html has no <title>\npage.html has no heading\npage.html has no viewport meta tag",
        ),
        (
            "rendered-forbid",
            "index.html publishes \"sidebar-toggle-anchor\"",
        ),
        (
            "rendered-widgets",
            "index.html has no search toggle\nindex.html has no sidebar toggle",
        ),
        (
            "rendered-code",
            "index.html renders no code block\nindex.html renders no highlighted code block",
        ),
    ];
    let expected: Vec<(&str, String)> = expected
        .into_iter()
        .map(|(name, report)| (name, report.to_owned()))
        .collect();
    assert_eq!(actual, expected);
}

fn with_link(link: &str) -> String {
    PAGE.replace("<p>", &format!("<p><a href=\"{link}\">x</a> "))
}

fn findings_for(name: &str, page: &str) -> Vec<RenderedFinding> {
    let guard = site(name);
    let dir = guard.path();
    write_file(dir, "page.html", page);
    let findings = check_rendered(&rendered(dir), &[]);
    fs::remove_dir_all(dir).expect("remove the rendered site");
    findings
}

fn report_for(name: &str, page: &str) -> String {
    joined(&findings_for(name, page))
}

#[test]
fn a_dangling_same_page_anchor_fails_like_a_cross_page_one() {
    let findings = findings_for("rendered-same", &with_link("#missing-heading"));
    assert!(
        matches!(
            findings.as_slice(),
            &[RenderedFinding::MissingAnchor { ref route, ref link }]
                if route == "page.html" && link == "#missing-heading"
        ),
        "{findings:?}"
    );
    let full = report_for(
        "rendered-same-full",
        &with_link("page.html#missing-heading"),
    );
    assert_eq!(
        [joined(&findings), full],
        [
            "page.html links to missing anchor '#missing-heading'",
            "page.html links to missing anchor 'page.html#missing-heading'",
        ]
    );
}

#[test]
fn present_empty_and_query_fragments_hold() {
    for link in [
        "#usage",
        "#",
        "#top",
        "page.html#usage",
        "page.html?x=1#usage",
        "?x=1#usage",
    ] {
        let findings = findings_for("rendered-frag-ok", &with_link(link));
        assert!(findings.is_empty(), "{link}: {}", joined(&findings));
    }
    let bad = report_for("rendered-query-bad", &with_link("page.html?x=1#nope"));
    assert_eq!(
        bad,
        "page.html links to missing anchor 'page.html?x=1#nope'"
    );
}

#[test]
fn encoded_fragments_match_decoded_ids() {
    let page = with_link("#caf%C3%A9")
        .replace("id=\"usage\"", "id=\"caf\u{e9}\"")
        .replace("\"#usage\"", "\"#caf\u{e9}\"");
    let findings = findings_for("rendered-enc", &page);
    assert!(findings.is_empty(), "{}", joined(&findings));
    let plus = with_link("#a+b")
        .replace("id=\"usage\"", "id=\"a b\"")
        .replace("\"#usage\"", "\"#a b\"");
    let bad = report_for("rendered-malformed", &with_link("#bad%zz"));
    assert_eq!(
        [report_for("rendered-plus", &plus), bad],
        [
            "page.html links to missing anchor '#a+b'",
            "page.html links to malformed anchor encoding '#bad%zz'",
        ]
    );
}

#[test]
fn fragments_percent_decode_without_plus_conversion() {
    assert_eq!(decode_fragment("a%20b+c").as_deref(), Some("a b+c"));
    assert_eq!(decode_fragment("%"), None);
    assert_eq!(decode_fragment("%FF"), None);
}

#[test]
fn an_empty_site_fails() {
    let guard = dx_test_scratch::tempdir("rendered-empty");
    let dir = guard.path();
    let findings = check_rendered(&rendered(dir), &[]);
    assert!(
        matches!(findings.as_slice(), &[RenderedFinding::NoPages]),
        "{findings:?}"
    );
    assert_eq!(joined(&findings), "rendered site has no HTML page");
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

#[test]
fn an_empty_search_object_fails() {
    let guard = site("rendered-search-object");
    let dir = guard.path();
    write_file(dir, "searchindex.js", "var search = 1;\n");
    let findings = check_rendered(&rendered(dir), &[]);
    assert!(
        matches!(findings.as_slice(), &[RenderedFinding::NoSearchObject]),
        "{findings:?}"
    );
    assert_eq!(joined(&findings), "the search index holds no search object");
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

#[test]
fn the_usage_line_names_every_rendered_flag() {
    assert_eq!(
        usage(),
        "usage: site_check --rendered DIR [--landing] [--forbid TEXT]..."
    );
}

#[test]
fn link_targets_split_into_a_route_and_an_anchor() {
    assert_eq!(
        split_target("docs/a.html#usage"),
        ("docs/a.html".into(), "usage".into())
    );
    assert_eq!(
        split_target("docs/a.html"),
        ("docs/a.html".into(), String::new())
    );
    assert_eq!(split_target("#usage"), (String::new(), "usage".into()));
}

#[test]
fn only_relative_targets_stay_inside_the_site() {
    for (target, inside) in [
        ("docs/a.html", true),
        ("#usage", false),
        ("https://example.com", false),
        ("//example.com", false),
        ("mailto:docs@example.com", false),
        ("", false),
    ] {
        assert_eq!(is_internal(target), inside, "{target}");
    }
}

#[test]
fn relative_targets_resolve_against_their_page() {
    assert_eq!(resolve("index.html", "docs/a.html"), "docs/a.html");
    assert_eq!(resolve("docs/index.html", "a.html"), "docs/a.html");
    assert_eq!(resolve("docs/cli/index.html", "../a.html"), "docs/a.html");
    assert_eq!(resolve("docs/index.html", "../../a.html"), "a.html");
    assert_eq!(resolve("docs/index.html", "./a.html"), "docs/a.html");
}

#[test]
fn a_hashed_search_index_is_found() {
    let guard = site("rendered-hashed-index");
    let dir = guard.path();
    fs::rename(
        dir.join("searchindex.js"),
        dir.join("searchindex-c0036e0f.js"),
    )
    .expect("hash the search index");
    let findings = check_rendered(&rendered(dir), &[]);
    assert!(findings.is_empty(), "{}", joined(&findings));
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

#[test]
fn several_search_indexes_fail() {
    let guard = site("rendered-two-indexes");
    let dir = guard.path();
    write_file(dir, "searchindex-c0036e0f.js", "window.search = {};\n");
    let findings = check_rendered(&rendered(dir), &[]);
    assert!(
        matches!(
            findings.as_slice(),
            &[RenderedFinding::Asset(AssetError::Several { ref logical })] if logical == "searchindex.js"
        ),
        "{findings:?}"
    );
    assert_eq!(
        joined(&findings),
        "rendered site has several searchindex.js files"
    );
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

fn read_path(findings: &[RenderedFinding]) -> Option<&Path> {
    match findings {
        &[RenderedFinding::Read(ref error)] => Some(error.path()),
        _ => None,
    }
}

#[test]
fn an_unreadable_page_is_reported_with_its_path() {
    let guard = site("rendered-bad-page");
    let dir = guard.path();
    fs::write(dir.join("page.html"), b"\xff").expect("write");
    let findings = check_rendered(&rendered(dir), &[]);
    assert_eq!(
        read_path(&findings),
        Some(dir.join("page.html").as_path()),
        "{findings:?}"
    );
    assert_eq!(
        route_report(&rendered(dir)),
        format!(
            "cannot read {}: stream did not contain valid UTF-8; save it as UTF-8",
            dir.join("page.html").display()
        )
    );
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

#[test]
fn an_unreadable_search_index_is_reported_with_its_path() {
    let guard = site("rendered-bad-index");
    let dir = guard.path();
    fs::write(dir.join("searchindex.js"), b"\xff").expect("write");
    let findings = check_rendered(&rendered(dir), &[]);
    assert_eq!(
        read_path(&findings),
        Some(dir.join("searchindex.js").as_path()),
        "{findings:?}"
    );
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

#[test]
fn a_missing_root_is_reported_as_unlisted() {
    let guard = dx_test_scratch::tempdir("rendered-no-root");
    let root = guard.path().join("absent");
    let findings = check_rendered(&rendered(&root), &[]);
    assert!(
        matches!(
            findings.as_slice(),
            &[RenderedFinding::Read(PathIoError::List { ref path, .. })] if *path == root
        ),
        "{findings:?}"
    );
}

#[test]
fn a_vanished_page_fails_the_forbid_scan() {
    let guard = site("rendered-vanished");
    let dir = guard.path();
    let gone = [Page {
        route: "gone.html".to_owned(),
        ..Page::default()
    }];
    let error = first_publisher(dir, &gone, "x").unwrap_err();
    assert_eq!(error.path(), dir.join("gone.html"));
    fs::remove_dir_all(dir).expect("remove the rendered site");
}

#[test]
fn an_asset_resolves_to_its_exact_or_hashed_file() {
    let guard = dx_test_scratch::tempdir("rendered-asset-resolve");
    let dir = guard.path();
    write_file(dir, "css/general-0a1b.css", "");
    write_file(dir, "book.js", "");
    write_file(dir, "book-xyz.js", "");
    assert_eq!(
        asset(dir, "css/general.css").expect("a hashed asset"),
        dir.join("css/general-0a1b.css")
    );
    assert_eq!(
        asset(dir, "book.js").expect("an exact asset"),
        dir.join("book.js")
    );
}

#[test]
fn an_asset_that_is_missing_or_repeated_is_refused() {
    let guard = dx_test_scratch::tempdir("rendered-asset-refused");
    let dir = guard.path();
    write_file(dir, "css/general.css", "");
    write_file(dir, "css/general-00ff.css", "");
    let several = asset(dir, "css/general.css").expect_err("two candidates");
    assert!(matches!(several, AssetError::Several { .. }), "{several:?}");
    assert_eq!(
        several.to_string(),
        "rendered site has several css/general.css files"
    );
    let missing = asset(dir, "css/print.css").expect_err("no candidate");
    assert!(matches!(missing, AssetError::Missing { .. }), "{missing:?}");
    assert_eq!(missing.to_string(), "rendered site has no css/print.css");
    let unlisted = asset(dir, "fonts/fonts.css").expect_err("no directory");
    assert!(
        matches!(unlisted, AssetError::List { ref source, .. } if source.path() == dir.join("fonts")),
        "{unlisted:?}"
    );
    assert_eq!(
        unlisted.to_string(),
        format!(
            "rendered site has no fonts/fonts.css: cannot list {}: {}",
            dir.join("fonts").display(),
            fs::read_dir(dir.join("fonts")).expect_err("no fonts directory")
        )
    );
}

#[test]
fn broken_links_are_found_in_written_pages_of_any_book() {
    let guard = dx_test_scratch::tempdir("rendered-broken-links");
    let dir = guard.path();
    write_file(
        dir,
        "index.html",
        "<h1 id=\"top\">t</h1><a href=\"#top\">a</a><a href=\"/other/\">b</a><a href=\"tel:1\">c</a><a href=\"gone.html\">d</a><img src=\"gone.png\">",
    );
    write_file(dir, "api/lib.html", "<a href=\"gone.html\">a</a>");
    write_file(dir, "print.html", "<a href=\"gone.html\">a</a>");
    let findings = broken_links(dir).expect("read the site");
    assert_eq!(
        joined(&findings),
        "index.html links to missing 'gone.html'\nindex.html references missing asset 'gone.png'"
    );
}
