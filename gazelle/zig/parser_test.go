package zig

import (
	"strings"
	"testing"
)

func TestParseImportsKeepsModuleNames(t *testing.T) {
	src := `const std = @import("std");
const util = @import("util.zig");
const data = @import("data.zon");
const greet = @import ( "greet" );
// const dead = @import("commented_out");
/// const doc = @import("doc_comment");
const text = "@import(\"in_a_string\")";
const multi =
    \\@import("in_a_multiline_string")
;
const quote = '"';
const json = @import("json_lib");
const again = @import("greet");
`
	got := strings.Join(analyze([]byte(src)).imports, ",")
	if got != "greet,json_lib,std" {
		t.Errorf("imports = %q, want greet,json_lib,std", got)
	}
}

func TestParseImportsIgnoresDynamicArguments(t *testing.T) {
	src := "const name = \"x\";\nconst m = @import(name);\nconst n = @import(\"a\" ++ \"b\");\n"
	if got := analyze([]byte(src)).imports; len(got) != 0 {
		t.Errorf("imports = %v, want none", got)
	}
}

func TestParseImportsSurvivesUnterminatedText(t *testing.T) {
	for _, src := range []string{
		"const s = \"open", "const s = \"x\\", "@import(", "'",
		"@import(\"greet\n)", "@embedFile(\"a.txt\n)", "@import(\"a.zig\n)", "@import(\"std",
	} {
		if got := analyze([]byte(src)).imports; len(got) != 0 {
			t.Errorf("imports of %q = %v, want none", src, got)
		}
		if got := analyze([]byte(src)).fileRefs; len(got) != 0 {
			t.Errorf("fileRefs of %q = %v, want none", src, got)
		}
		if analyze([]byte(src)).main {
			t.Errorf("main of %q = true, want false", src)
		}
	}
}

func TestDefinesMain(t *testing.T) {
	cases := map[string]bool{
		"pub fn main() !void {}\n":                             true,
		"pub fn main(init: std.process.Init) !void {}\n":       true,
		"fn main() void {}\n":                                  false,
		"// pub fn main() void {}\n":                           false,
		"const s = \"pub fn main() void {}\";\n":               false,
		"pub fn mainLoop() void {}\n":                          false,
		"pub export fn main(argc: c_int) c_int { return 0; }":  true,
		"pub inline fn main() void {}":                         true,
		"export fn main() void {}":                             false,
		"const x = struct {\n    pub fn other() void {}\n};\n": false,
	}
	for src, want := range cases {
		if got := analyze([]byte(src)).main; got != want {
			t.Errorf("main of %q = %v, want %v", src, got, want)
		}
	}
}

func TestStdlibModules(t *testing.T) {
	for _, name := range []string{"std", "builtin", "root", "bazel_builtin", "c"} {
		if !IsStdLib(name) {
			t.Errorf("%s is not stdlib", name)
		}
	}
	if IsStdLib("greet") {
		t.Error("greet is stdlib")
	}
}

func TestParseFileRefs(t *testing.T) {
	src := `const std = @import("std");
const util = @import("util.zig");
const data = @import("data.zon");
const text = @embedFile("greeting.txt");
const again = @embedFile ( "greeting.txt" );
// const dead = @embedFile("commented_out.txt");
const quoted = "@embedFile(\"in_a_string.txt\")";
const multi =
    \\@embedFile("in_a_multiline_string.txt")
;
const name = "dynamic.txt";
const dynamic = @embedFile(name);
const empty = @embedFile("");
`
	got := strings.Join(analyze([]byte(src)).fileRefs, ",")
	if got != "data.zon,greeting.txt,util.zig" {
		t.Errorf("file refs = %q, want data.zon,greeting.txt,util.zig", got)
	}
}

func TestParseTexts(t *testing.T) {
	src := `const std = @import("std");
const text = @embedFile("greeting.txt");
// "commented_out.txt"
const multi =
    \\"in_a_multiline_string.txt"
;
test "a name" {
    const file = try open("testdata/a.txt", "r");
    try std.testing.expectEqual("", 'c');
    _ = file;
}
`
	got := strings.Join(analyze([]byte(src)).texts, ",")
	if got != "r,testdata/a.txt" {
		t.Errorf("texts = %q, want r,testdata/a.txt", got)
	}
}

func TestHasTests(t *testing.T) {
	cases := map[string]bool{
		"test \"adds\" {}\n":                              true,
		"test {}\n":                                       true,
		"fn add() void {}\ntest add {}\n":                 true,
		"const open = '{';\ntest \"adds\" {}\n":           true,
		"const S = struct {\n    test \"inner\" {}\n};\n": false,
		"// test \"adds\" {}\n":                           false,
		"const s = \"test {}\";\n":                        false,
		"const testing = 1;\n":                            false,
	}
	for src, want := range cases {
		if got := analyze([]byte(src)).tests; got != want {
			t.Errorf("tests of %q = %v, want %v", src, got, want)
		}
	}
}
