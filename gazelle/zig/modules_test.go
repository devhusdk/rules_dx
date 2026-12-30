package zig

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestAModuleAddedByTheBuildScriptNamesItsLibrary(t *testing.T) {
	added := func(name, root string) string {
		return "const " + name + " = b.addModule(\"" + name + "\", .{ .target = target, .root_source_file = b.path(\"" + root + "\") });\n"
	}
	cases := []struct {
		name, script, main, importName string
	}{
		{"the added module", added("web", "src/web.zig"), "web.zig", "web"},
		{"a module of another folder", added("web", "lib/web.zig") + added("demo", "src/entry.zig"), "entry.zig", "demo"},
		{"two modules in one folder", added("web", "src/web.zig") + added("api", "src/entry.zig"), "src.zig", ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{
				"demo/build.zig":     "pub fn build(b: *std.Build) void {\n" + tc.script + "}\n",
				"demo/src/entry.zig": "",
				"demo/src/src.zig":   "",
				"demo/src/web.zig":   "",
			}
			args := fixture.Args(t, "demo/src", files, []string{"entry.zig", "src.zig", "web.zig"})
			lib := NewLanguage().GenerateRules(args).Gen[0]
			if got := lib.AttrString("main"); got != tc.main {
				t.Errorf("main = %q, want %q", got, tc.main)
			}
			if got := lib.AttrString("import_name"); got != tc.importName {
				t.Errorf("import_name = %q, want %q", got, tc.importName)
			}
		})
	}
}

func TestAModuleThatLinksLibcSetsItOnItsRule(t *testing.T) {
	added := func(call, linked string) string {
		return "const web = " + call + ".{ .root_source_file = b.path(\"src/web.zig\")" + linked + " });\n"
	}
	cases := []struct {
		name, script string
		linked       bool
	}{
		{"an added module", added(`b.addModule("web", `, ", .link_libc = true"), true},
		{"a created module", added("b.createModule(", ", .link_libc = true"), true},
		{"turned off", added("b.createModule(", ", .link_libc = false"), false},
		{"unset", added(`b.addModule("web", `, ""), false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{
				"demo/build.zig":   "pub fn build(b: *std.Build) void {\n" + tc.script + "}\n",
				"demo/src/web.zig": "",
			}
			args := fixture.Args(t, "demo/src", files, []string{"web.zig"})
			lib := NewLanguage().GenerateRules(args).Gen[0]
			if got := lib.Attr("link_libc") != nil; got != tc.linked {
				t.Errorf("link_libc set = %v, want %v", got, tc.linked)
			}
		})
	}
}
