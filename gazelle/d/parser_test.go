package d

import (
	"reflect"
	"strings"
	"testing"
)

func analyzed(t *testing.T, src string) Info {
	t.Helper()
	info, err := Analyze([]byte(src))
	if err != nil {
		t.Fatalf("Analyze(%q): %v", src, err)
	}
	return info
}

func TestParseImports(t *testing.T) {
	tests := []struct {
		name string
		src  string
		want []string
	}{
		{"plain", "import a.b;\n", []string{"a.b"}},
		{"multiple", "import a.b, c.d;\n", []string{"a.b", "c.d"}},
		{"selective", "import std.stdio : writeln, writefln;\nimport app.x : y, z = w;\n", []string{"app.x", "std.stdio"}},
		{"renamed", "import io = core.stdc.stdio;\n", []string{"core.stdc.stdio"}},
		{"static and public", "static import a.b;\npublic import c.d;\nprivate import e.f;\n", []string{"a.b", "c.d", "e.f"}},
		{"function scope", "void f() { import a.b; }\n", []string{"a.b"}},
		{"version", "version (linux) { import a.b; } else { import c.d; }\n", []string{"a.b", "c.d"}},
		{"static if", "static if (true) { import a.b; }\n", []string{"a.b"}},
		{"nested comment", "/+ outer /+ import fake.one; +/ import fake.two; +/\nimport real.one;\n", []string{"real.one"}},
		{"line and block comments", "// import fake.a;\n/* import fake.b; */\nimport real.one;\n", []string{"real.one"}},
		{"token string", "enum s = q{ import fake.two; };\nimport real.one;\n", []string{"real.one"}},
		{"mixin string", "mixin(\"import fake.three;\");\nimport real.one;\n", []string{"real.one"}},
		{"string import is not an import", "string t = import(\"data.txt\");\n", nil},
		{"duplicates", "import a.b;\nimport a.b;\n", []string{"a.b"}},
		{"bom and shebang", "\xef\xbb\xbf#!/usr/bin/env rdmd\nimport a.b;\n", []string{"a.b"}},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			got := analyzed(t, tc.src).Imports
			if !reflect.DeepEqual(got, tc.want) && (len(got) != 0 || len(tc.want) != 0) {
				t.Fatalf("Imports = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestParseModule(t *testing.T) {
	tests := []struct{ name, src, want string }{
		{"declared", "module app.util;\n", "app.util"},
		{"doc comment first", "/** doc */ module app.util;\nimport a.b;\n", "app.util"},
		{"attribute", "@safe module app.util;\n", "app.util"},
		{"none", "import a.b;\n", ""},
		{"single segment", "module demo;\n", "demo"},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			if got := analyzed(t, tc.src).Module; got != tc.want {
				t.Fatalf("Module = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestParseStringImports(t *testing.T) {
	info := analyzed(t, "string a = import(\"data.txt\");\nstring b = import(r\"raw.txt\");\nenum c = import(`tick.txt`);\n")
	if info.StringImportErr != nil {
		t.Fatal(info.StringImportErr)
	}
	if want := []string{"data.txt", "raw.txt", "tick.txt"}; !reflect.DeepEqual(info.StringImports, want) {
		t.Fatalf("StringImports = %v, want %v", info.StringImports, want)
	}
	for _, src := range []string{
		"string a = import(name);\n",
		"string a = import(\"a\" ~ \"b\");\n",
		"string a = import(\"a\\n\");\n",
	} {
		if err := analyzed(t, src).StringImportErr; err == nil || !strings.Contains(err.Error(), "not a string literal") {
			t.Fatalf("StringImportErr(%q) = %v, want non-literal error", src, err)
		}
	}
}

func TestDefinesMain(t *testing.T) {
	tests := []struct {
		name string
		src  string
		want bool
	}{
		{"plain", "void main() {}", true},
		{"with args", "int main(string[] args) { return 0; }", true},
		{"extern C", "extern(C) int main(int argc, char** argv) { return 0; }\n", true},
		{"version", "version (linux) { void main() {} }", true},
		{"version else", "version (a) {} else { void main() {} }", true},
		{"else version", "version (a) {} else version (b) { void main() {} }", true},
		{"debug", "debug { void main() {} }", true},
		{"static if", "static if (true) { void main() {} }", true},
		{"attribute block", "@safe { void main() {} }", true},
		{"extern block", "extern (C) { void main() {} }", true},
		{"version after import", "import std.stdio;\nversion (Posix) { void main() {} }", true},
		{"version after selective import", "import std.stdio : writeln;\nversion (Posix) { void main() {} }", true},
		{"static if on import expression", "static if (import(\"f\").length) { void main() {} }", true},
		{"struct after import", "import a;\nstruct S { void main() {} }", false},
		{"struct", "struct S { void main() {} }", false},
		{"class", "class C { void main() {} }", false},
		{"function body", "void f() { void main() {} }", false},
		{"template", "template T() { void main() {} }", false},
		{"version in struct", "struct S { version (a) { void main() {} } }", false},
		{"call", "void f() { main(); }", false},
		{"unittest", "unittest { void main() {} }", false},
		{"unittest version", "version (unittest) void main() {}", false},
		{"unittest version block", "version (unittest) { void main() {} }", false},
		{"after unittest version", "version (unittest) { int x; }\nvoid main() {}", true},
		{"none", "void other() {}", false},
		{"word in body", "void f() { auto main = 1; }\n", false},
		{"comment", "// void main() {}\n", false},
		{"other name", "void mainly() {}\n", false},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			if got := analyzed(t, tc.src).DefinesMain; got != tc.want {
				t.Fatalf("DefinesMain = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestHasUnittest(t *testing.T) {
	if !analyzed(t, "unittest { assert(1 == 1); }\n").HasUnittest {
		t.Fatal("unittest block not found")
	}
	if analyzed(t, "// unittest {}\nvoid f() {}\n").HasUnittest {
		t.Fatal("comment taken for a unittest")
	}
}

func TestAnalyzeReportsErrorLine(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"open string", "module a;\n\nstring x = \"open;\n", "line 3"},
		{"import without a name", "module a;\nimport ;\n", "line 2: malformed import"},
		{"import without a semicolon", "module a;\n\nimport a.b\nvoid f() {}\n", "line 3: malformed import"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, err := Analyze([]byte(tc.src)); err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("Analyze error = %v, want %q", err, tc.want)
			}
		})
	}
}

func TestIsForeign(t *testing.T) {
	tests := []struct {
		name string
		src  string
		want bool
	}{
		{"make deps", "build/foo.o: foo.c foo.h \\\n bar.h\n", true},
		{"make deps with path", "/abs/foo.o: foo.c\n", true},
		{"dtrace pragma", "#pragma D option quiet\nBEGIN { }\n", true},
		{"dtrace shebang", "#!/usr/sbin/dtrace -s\nBEGIN { }\n", true},
		{"dtrace provider", "provider app {\n  probe start(int);\n};\n", true},
		{"d module", "module a.b;\nimport std.stdio : writeln;\n", false},
		{"d selective import first", "import std.stdio : writeln;\n", false},
		{"d comment first", "// a.b: c\nmodule a;\n", false},
		{"rdmd script", "#!/usr/bin/env rdmd\nvoid main() {}\n", false},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			if got := IsForeign([]byte(tc.src)); got != tc.want {
				t.Fatalf("IsForeign = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestIsStdLib(t *testing.T) {
	for _, name := range []string{"std.stdio", "core.stdc.stdio", "etc.c.zlib", "ldc.attributes", "object", "std"} {
		if !IsStdLib(name) {
			t.Errorf("IsStdLib(%q) = false", name)
		}
	}
	for _, name := range []string{"app.core", "objects", "stdx.thing", "app.std"} {
		if IsStdLib(name) {
			t.Errorf("IsStdLib(%q) = true", name)
		}
	}
}
