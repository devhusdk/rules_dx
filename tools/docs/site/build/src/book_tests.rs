use super::{
    Api, Book, add_chapters, build_book, rebase_includes, source_url, stage_api, stage_src,
};
use crate::run_mdbook;
use dx_test_scratch::{tempdir, write_file};
use dx_testing::env_rlocation;
use std::fs;
use std::path::Path;

#[test]
fn a_book_reads_its_directories_and_repository() {
    let guard = tempdir("book-read");
    let root = guard.path();
    write_file(root, "book.toml", "[book]\ntitle = \"t\"\n");
    let plain = Book::read(root).expect("a plain book");
    assert_eq!(plain.src, root.join("src"));
    assert_eq!(plain.build_dir, root.join("book"));
    assert_eq!(plain.source_url, "");
    write_file(
        root,
        "book.toml",
        "[book]\nsrc = \"pages\"\n[build]\nbuild-dir = \"out\"\n[output.html]\ngit-repository-url = \"https://github.com/me/lib\"\n",
    );
    let set = Book::read(root).expect("a book with settings");
    assert_eq!(set.src, root.join("pages"));
    assert_eq!(set.build_dir, root.join("out"));
    assert_eq!(set.source_url, "https://github.com/me/lib/blob/HEAD/");
    write_file(root, "book.toml", "[book\n");
    let error = Book::read(root)
        .expect_err("a broken book.toml")
        .to_string();
    assert!(error.contains("book.toml"), "{error}");
}

#[test]
fn source_links_follow_the_host_of_the_repository() {
    for (repository, expected) in [
        (
            "https://github.com/me/lib",
            "https://github.com/me/lib/blob/HEAD/",
        ),
        (
            "https://github.com/me/lib.git",
            "https://github.com/me/lib/blob/HEAD/",
        ),
        (
            "https://github.com/me/lib/tree/main/docs",
            "https://github.com/me/lib/blob/HEAD/",
        ),
        (
            "https://github.acme.test/me/lib/",
            "https://github.acme.test/me/lib/blob/HEAD/",
        ),
        (
            "https://gitlab.com/group/sub/lib",
            "https://gitlab.com/group/sub/lib/-/blob/HEAD/",
        ),
        (
            "https://gitlab.com/me/lib/-/tree/main",
            "https://gitlab.com/me/lib/-/blob/HEAD/",
        ),
        ("https://git.example.test/me/lib", ""),
        ("https://github.com/me", ""),
        ("me/lib", ""),
    ] {
        assert_eq!(source_url(repository), expected, "{repository}");
    }
}

#[test]
fn includes_that_leave_the_pages_still_reach_their_file() {
    let rebase = |text: &str| {
        rebase_includes(
            text,
            Path::new("/w/docs/src"),
            Path::new("/w/docs/src/guide"),
            Path::new("/w/.cache/work/src/guide"),
        )
    };
    for (text, expected) in [
        (
            "a {{#include ../../../lib/a.rs:part}} b",
            "a {{#include ../../../../lib/a.rs:part}} b",
        ),
        (
            "{{ #rustdoc_include ../../x.rs:1:3 }}",
            "{{ #rustdoc_include ../../../../docs/x.rs:1:3 }}",
        ),
        (
            "{{#playground ../../x.rs editable}}{{#include ../../y.md}}",
            "{{#playground ../../../../docs/x.rs editable}}{{#include ../../../../docs/y.md}}",
        ),
        ("{{#include ../a.md}}", "{{#include ../a.md}}"),
        ("\\{{#include ../../x.rs}}", "\\{{#include ../../x.rs}}"),
        ("{{#title ../../x}} {{ x", "{{#title ../../x}} {{ x"),
    ] {
        assert_eq!(rebase(text), expected);
    }
}

#[test]
fn the_api_chapters_go_after_the_last_numbered_chapter() {
    for (summary, expected) in [
        (
            "# Summary\n\n[Intro](a.md)\n\n- [B](b.md)\n  1. [C](c.md)\n\n---\n\n[End](e.md)\n",
            "# Summary\n\n[Intro](a.md)\n\n- [B](b.md)\n  1. [C](c.md)\n\n- [API](api.md)\n\n\n---\n\n[End](e.md)\n",
        ),
        (
            "# Summary\n\n[Intro](a.md)\n",
            "# Summary\n\n[Intro](a.md)\n\n- [API](api.md)\n",
        ),
    ] {
        assert_eq!(add_chapters(summary, "- [API](api.md)\n"), expected);
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("read a staged file")
}

#[test]
fn staging_takes_the_pages_and_leaves_build_output_behind() {
    let guard = tempdir("book-stage");
    let root = guard.path();
    write_file(root, "book.toml", "[book]\nsrc = \".\"\n");
    write_file(root, "SUMMARY.md", "- [A](a.md)\n");
    write_file(root, "a.md", "# A\n");
    write_file(root, "img/a.svg", "<svg/>");
    write_file(root, "book/index.html", "old");
    write_file(root, ".git/HEAD", "ref");
    let book = Book::read(root).expect("the book");
    let staged = root.join(".cache/src");
    let mut pages = Vec::new();
    stage_src(&book, &book.src, &staged, &mut pages).expect("stage the pages");
    pages.sort();
    assert_eq!(pages, ["SUMMARY.md", "a.md"]);
    assert_eq!(read(&staged.join("img/a.svg")), "<svg/>");
    for gone in ["book", ".git", ".cache"] {
        assert!(!staged.join(gone).exists(), "{gone}");
    }

    write_file(root, "work/tree/lib/f.md", "# f\n");
    write_file(root, "work/summary", "- [API](api.md)\n");
    write_file(root, "work/page", "# API\n");
    let api = Api {
        page: root.join("work/page"),
        summary: root.join("work/summary"),
        tree: root.join("work/tree"),
    };
    stage_api(&api, &staged).expect("stage the API");
    assert_eq!(read(&staged.join("api/lib/f.md")), "# f\n");
    assert_eq!(read(&staged.join("api.md")), "# API\n");
    let error = stage_api(&api, &staged).expect_err("the pages are taken");
    assert_eq!(
        error.to_string(),
        "the book has its own page 'api/lib/f.md', where the API reference goes"
    );
}

#[test]
fn a_missing_mdbook_names_the_binary() {
    let guard = tempdir("book-mdbook");
    let root = guard.path();
    write_file(root, "book.toml", "");
    write_file(root, "src/SUMMARY.md", "- [A](a.md)\n");
    let book = Book::read(root).expect("the book");
    let error = build_book(&root.join("no-mdbook"), &book, None, &root.join("work"))
        .expect_err("no mdbook")
        .to_string();
    assert!(error.contains("no-mdbook"), "{error}");
}

#[test]
fn a_failing_mdbook_shows_what_it_printed() {
    let guard = tempdir("book-failing");
    let root = guard.path();
    write_file(root, "book.toml", "[book]\ntitle = 3\n");
    write_file(root, "src/SUMMARY.md", "- [A](a.md)\n");
    write_file(root, "src/a.md", "# A\n");
    let book = Book::read(root).expect("the book");
    let error = build_book(&env_rlocation("DX_MDBOOK"), &book, None, &root.join("work"))
        .expect_err("a bad book.toml")
        .to_string();
    assert!(error.contains("failed with exit"), "{error}");
    assert!(error.contains("title"), "{error}");
}

#[test]
fn a_book_renders_with_its_own_theme_files_and_the_api() {
    let guard = tempdir("book-render");
    let root = guard.path();
    for (path, text) in [
        (
            "docs/book.toml",
            "[book]\ntitle = \"t\"\n[output.html]\nadditional-css = [\"own.css\"]\n",
        ),
        ("docs/own.css", "body { color: teal; }\n"),
        (
            "docs/src/SUMMARY.md",
            "- [Start](README.md)\n- [Guide](guide/README.md)\n",
        ),
        (
            "docs/src/README.md",
            "# Start\n\n[API](api.md) [Guide](guide/README.md)\n",
        ),
        (
            "docs/src/guide/README.md",
            "# Guide\n\n{{#include ../../../lib/note.txt}}\n",
        ),
        ("lib/note.txt", "taken from the library\n"),
        ("api/summary", "- [API](api.md)\n    - [lib](api/lib.md)\n"),
        ("api/page", "# API Reference\n"),
        ("api/tree/lib.md", "# lib\n"),
    ] {
        write_file(root, path, text);
    }
    let book = Book::read(&root.join("docs")).expect("the book");
    let api = Api {
        page: root.join("api/page"),
        summary: root.join("api/summary"),
        tree: root.join("api/tree"),
    };
    let site = build_book(
        &env_rlocation("DX_MDBOOK"),
        &book,
        Some(&api),
        &root.join("work"),
    )
    .expect("render the book");
    assert!(read(&site.join("guide/index.html")).contains("taken from the library"));
    assert!(read(&site.join("api/lib.html")).contains("<h1"));
    assert!(read(&site.join("api.html")).contains("API Reference"));
    assert!(site.join("guide/README.html").is_file());
    assert!(!root.join("docs/book").exists());
}

#[test]
fn a_failed_mdbook_build_reports_what_mdbook_printed() {
    let guard = tempdir("book-mdbook-cause");
    let root = guard.path();
    write_file(root, "book.toml", "[book]\ntitle = 1\n");
    write_file(root, "src/SUMMARY.md", "# Summary\n");

    let error = run_mdbook(&env_rlocation("DX_MDBOOK"), root, &root.join("out"), &[])
        .expect_err("a bad setting")
        .to_string();

    assert!(error.contains("exited with code"), "{error}");
    assert!(error.contains("expected a string"), "{error}");
}

#[test]
fn a_problem_mdbook_only_logs_fails_the_build() {
    let guard = tempdir("book-mdbook-log");
    let root = guard.path();
    write_file(root, "book.toml", "[book]\ntitle = \"t\"\n");
    write_file(root, "src/SUMMARY.md", "- [Start](start.md)\n");
    write_file(root, "src/start.md", "{{#include missing.md}}\n");

    let error = run_mdbook(&env_rlocation("DX_MDBOOK"), root, &root.join("out"), &[])
        .expect_err("a broken include")
        .to_string();

    assert!(error.contains("missing.md"), "{error}");
}
