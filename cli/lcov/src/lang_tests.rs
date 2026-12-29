use crate::lang::{COVERED_LANGUAGES, LineComment};
use crate::{find_ignores, is_covered_language};

fn marker(kind: &str) -> String {
    ["LCOV", "_EXCL", kind].concat()
}

fn file_lines(lines: &[String]) -> String {
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[test]
fn covered_languages_include_wrapped_langs() {
    for path in [
        "elf.rs",
        "elf.go",
        "elf.py",
        "elf.js",
        "elf.jsx",
        "elf.mjs",
        "elf.cjs",
        "elf.ts",
        "elf.tsx",
        "elf.mts",
        "elf.cts",
        "elf.java",
        "elf.kt",
        "elf.scala",
        "elf.lua",
        "elf.cs",
        "elf.fs",
        "elf.fsi",
        "elf.c",
        "elf.cc",
        "elf.cpp",
        "elf.cxx",
        "elf.h",
        "elf.hh",
        "elf.hpp",
        "elf.hxx",
        "elf.kts",
        "elf.rb",
        "elf.d",
        "elf.pl",
        "elf.pm",
        "elf.ps1",
        "elf.psm1",
        "elf.php",
        "elf.jl",
        "elf.erl",
        "elf.hrl",
        "elf.ml",
        "elf.zig",
        "elf.swift",
        "elf.dart",
        "elf.cu",
        "elf.ex",
        "elf.exs",
        "elf.f",
        "elf.F90",
        "elf.f95",
        "elf.f03",
        "elf.f08",
        "elf.cuh",
        "elf.inl",
        "elf.ipp",
        "elf.m",
        "elf.mm",
        "elf.rake",
        "elf.rego",
        "elf.ru",
        "elf.psgi",
        "elf.sc",
        "elf.fsx",
    ] {
        assert!(is_covered_language(path), "{path}");
    }
    for path in [
        "elf.pyi",
        "elf.mli",
        "elf.bzl",
        "elf.sh",
        "elf.md",
        "notes.txt",
        "elf.svelte",
        "elf.vue",
        "elf.d.ts",
    ] {
        assert!(!is_covered_language(path), "{path}");
    }
}

#[test]
fn every_covered_language_is_scanned_with_its_own_comment_marker() {
    fn marker_for(syntax: LineComment) -> &'static str {
        match syntax {
            LineComment::Bang => "!",
            LineComment::SlashSlash => "//",
            LineComment::Hash => "#",
            LineComment::Percent => "%",
            LineComment::DashDash => "--",
            LineComment::ParenStar => "(*",
        }
    }
    for &(extension, syntax) in COVERED_LANGUAGES {
        let path = format!("elf{extension}");
        let source = file_lines(&[format!(
            "{} {} - reason: fixture, issue: 1055.",
            marker_for(syntax),
            marker("_LINE")
        )]);
        assert!(is_covered_language(&path), "{path}");
        let ignores = find_ignores(&path, &source).unwrap();
        assert!(ignores.singles.contains_key(&1), "{path}");
    }
    for path in ["elf.d.ts", "elf.d.mts", "elf.d.cts"] {
        let source = file_lines(&[format!(
            "// {} - reason: fixture, issue: 1055.",
            marker("_LINE")
        )]);
        assert!(!is_covered_language(path), "{path}");
        assert!(find_ignores(path, &source).unwrap().singles.is_empty());
    }
}

#[test]
fn extension_match_ignores_case() {
    for path in ["Main.PY", "Lib.RS", "app.Ts", "src/Main.Java"] {
        assert!(is_covered_language(path), "{path}");
    }
    for path in ["types.D.TS", "types.d.MTS", "Notes.TXT", "RS"] {
        assert!(!is_covered_language(path), "{path}");
    }
    let marker = marker("_LINE");
    let rust = format!("let x = 1; // {marker} - reason: fixture, issue: 1055.\n");
    assert!(
        find_ignores("Lib.RS", &rust)
            .unwrap()
            .singles
            .contains_key(&1)
    );
    let python = format!("x = 1  # {marker} - reason: fixture, issue: 1055.\n");
    assert!(
        find_ignores("Main.PY", &python)
            .unwrap()
            .singles
            .contains_key(&1)
    );
}
