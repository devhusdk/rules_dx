package zig

import (
	"strings"
	"testing"
)

func TestSourceClassification(t *testing.T) {
	if !IsTestSource("greet_test.zig") || IsTestSource("greet.zig") {
		t.Error("test source classification is wrong")
	}
	if !IsBuildScript("build.zig") || !IsBuildScript("sub/build.zig") || IsBuildScript("builder.zig") {
		t.Error("build script classification is wrong")
	}
}

func TestOrderRootFirst(t *testing.T) {
	cases := []struct {
		name    string
		written string
		sources []string
		want    string
	}{
		{"greet", "a.zig", []string{"a.zig", "greet.zig", "root.zig"}, "greet.zig,a.zig,root.zig"},
		{"greet", "", []string{"a.zig", "root.zig"}, "root.zig,a.zig"},
		{"greet", "", []string{"a.zig", "lib.zig", "main.zig"}, "lib.zig,a.zig,main.zig"},
		{"greet", "", []string{"a.zig", "main.zig"}, "main.zig,a.zig"},
		{"greet", "b.zig", []string{"a.zig", "b.zig", "main.zig"}, "b.zig,a.zig,main.zig"},
		{"greet", "gone.zig", []string{"a.zig", "main.zig"}, "main.zig,a.zig"},
		{"greet", "", []string{"only.zig"}, "only.zig"},
		{"greet", "", []string{"greet/a.zig", "only.zig"}, "only.zig,greet/a.zig"},
	}
	runs := func(src string) bool { return src == "main.zig" }
	never := func(string) bool { return false }
	for _, tc := range cases {
		got, err := OrderRootFirst(tc.name, tc.written, tc.sources, never)
		if err != nil {
			t.Fatalf("OrderRootFirst(%s, %v): %v", tc.name, tc.sources, err)
		}
		if strings.Join(got, ",") != tc.want {
			t.Errorf("OrderRootFirst(%s, %v) = %v, want %s", tc.name, tc.sources, got, tc.want)
		}
	}
	for _, sources := range [][]string{{"a.zig", "b.zig"}, {"sub/greet.zig"}, {"a.zig", "main.zig"}} {
		if _, err := OrderRootFirst("greet", "", sources, runs); err == nil || !strings.Contains(err.Error(), "greet.zig, root.zig, lib.zig, main.zig, or write a zig_library \"greet\" with its main") {
			t.Errorf("OrderRootFirst(%v): err = %v, want the root candidates named", sources, err)
		}
	}
}

func TestManifestName(t *testing.T) {
	cases := []struct{ name, in, want string }{
		{"enum", ".{ .name = .demo }", "demo"},
		{"string", ".{ .name = \"demo-pkg\" }", "demo-pkg"},
		{"quoted", ".{ .name = .@\"x\" }", "x"},
		{"comment", ".{\n // .name = .decoy\n .name = .real,\n}", "real"},
		{"nested", ".{ .dependencies = .{ .foo = .{ .name = .decoy } }, .name = .real }", "real"},
		{"braceInString", ".{ .description = \"}\", .name = .real }", "real"},
		{"multiline", ".{ .description =\n \\\\ .name = .decoy }\n , .name = .real }", "real"},
		{"number", ".{ .name = 12 }", ""},
		{"absent", ".{ .version = \"1\" }", ""},
		{"empty", "", ""},
		{"truncated", ".{ .name = .demo", "demo"},
		{"truncatedString", ".{ .name = \"demo", ""},
		{"escapedQuote", ".{ .name = \"a\\\"b\" }", "a\"b"},
		{"bom", "\xEF\xBB\xBF.{ .name = .demo }", "demo"},
	}
	for _, tc := range cases {
		if got := manifestName([]byte(tc.in)); got != tc.want {
			t.Errorf("%s: manifestName(%q) = %q, want %q", tc.name, tc.in, got, tc.want)
		}
	}
}
