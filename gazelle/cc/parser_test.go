package cc

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	"github.com/odvcencio/gotreesitter/grammars/cpp"
)

func TestParseQuotedIncludesKeepsPath(t *testing.T) {
	got := lex([]byte("#include <vector>\n#include \"cc/tests/fixtures/hello/hello.h\"\n#include \"./x.h\"\n")).quoted
	want := []string{"cc/tests/fixtures/hello/hello.h", "x.h"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("quoted includes = %v, want %v", got, want)
	}
}

func TestParseQuotedIncludesAngleInert(t *testing.T) {
	if got := lex([]byte("#include <vector>\n#include <string>\n")).quoted; len(got) != 0 {
		t.Errorf("quoted includes angle-only = %v, want empty", got)
	}
}

func TestParseQuotedIncludesCommentsAndStringsInert(t *testing.T) {
	content := "// #include \"fake/comment.h\"\n/* #include \"fake/block.h\" */\n#include <string>\nconst char* s = \"#include \\\"fake/string.h\\\"\";\nchar c = '\"';\n#include \"real/kept.h\"\n"
	got := lex([]byte(content)).quoted
	want := []string{"real/kept.h"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("quoted includes = %v, want %v", got, want)
	}
}

func TestParseQuotedIncludesDedupedSorted(t *testing.T) {
	content := "#include \"zeta/z.h\"\n#include \"alpha/a.h\"\n#include \"zeta/z.h\"\n"
	got := lex([]byte(content)).quoted
	want := []string{"alpha/a.h", "zeta/z.h"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("quoted includes = %v, want %v", got, want)
	}
}

func TestParseQuotedIncludesEscapedQuoteInPath(t *testing.T) {
	got := lex([]byte("#include \"dir/a\\\"b.h\"\n")).quoted
	want := []string{"dir/a\\\"b.h"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("quoted includes escaped quote = %v, want %v", got, want)
	}
}

func TestParseQuotedIncludesMalformedRawStringsInert(t *testing.T) {
	for _, inert := range []string{
		`R"de lim(x)de lim"`,
		`R"abc`,
		`R"(hello`,
	} {
		if got := lex([]byte(inert)).quoted; len(got) != 0 {
			t.Errorf("inert %q: %v", inert, got)
		}
	}
}

func TestPrefixedRawStrings(t *testing.T) {
	for _, prefix := range []string{"", "u8", "u", "U", "L"} {
		content := prefix + `R"x(` + "\n#include \"fake.h\"\n)x\";\n#include \"real.h\"\n"
		if got := lex([]byte(content)).quoted; !reflect.DeepEqual(got, []string{"real.h"}) {
			t.Errorf("quoted includes(%q) = %v, want [real.h]", content, got)
		}
		src := prefix + `R"(int main() {})"`
		if lex([]byte(src)).main {
			t.Errorf("main(%q) = true, want false", src)
		}
	}
	for _, content := range []string{
		"fooLR\"x(\n#include \"a.h\"\n)x\"",
		"xu8R\"x(\n#include \"a.h\"\n)x\"",
	} {
		if got := lex([]byte(content)).quoted; !reflect.DeepEqual(got, []string{"a.h"}) {
			t.Errorf("quoted includes(%q) = %v, want [a.h]", content, got)
		}
	}
}

func TestDefinesMain(t *testing.T) {
	if !lex([]byte("#include <iostream>\nint main() { return 0; }\n")).main {
		t.Error("main missed a main definition")
	}
	for _, content := range []string{
		"extern \"C\" int main() {}\n",
		"extern \"C\" { int main() {} }\n",
		"#ifndef X\n#define X\nint main() {}\n#endif\n",
		"#if !defined(X)\n\n#define X\nint main() {}\n#endif\n",
		"#ifndef X\n#define X\n#ifdef Y\nint y;\n#else\nint n;\n#endif\nint main() {}\n#endif\n",
		"#ifdef X\nint x;\n#endif\nint main() {}\n",
		"#ifndef X\n#define X\nchar c = 'a\nint main() {}\n#endif\n",
	} {
		if !lex([]byte(content)).main {
			t.Errorf("main(%q) = false, want true", content)
		}
	}
	if !lex([]byte("int\nmain (int argc, char** argv) { return 0; }\n")).main {
		t.Error("main missed a split-line main")
	}
	for _, content := range []string{
		"int domain() { return 0; }\n",
		"#if 0\nint main() {}\n#endif\n",
		"#ifdef X\nint main() {}\n#endif\n",
		"#ifndef X\nint main() {}\n#endif\n",
		"#ifdef X\nint x;\n#else\nint main() {}\n#endif\n",
		"#if A\nint x;\n#elif B\nint main() {}\n#endif\n",
		"#ifndef X\n#define X\n#if 0\nint main() {}\n#endif\n#endif\n",
		"#if 0\nchar c = 'a\nint main() {}\n#endif\n",
		"int f() { obj.main(1); return 0; }\n",
		"void g() { Runner::main(2); }\n",
		"int Runner::main() { return 0; }\n",
		"namespace a { int main() { return 0; } }\n",
		"struct S { int main() { return 0; } };\n",
		"// int main() {}\n",
		"/* int main() {} */\n",
		"const char* s = \"int main() {}\";\n",
		"int Add(int a, int b) { return a + b; }\n",
		"R\"x(\nint main() {}\n)x\"",
		"LR\"(int main() {})\"",
		"u8R\"x(\nint main() {}\n)x\"",
	} {
		if lex([]byte(content)).main {
			t.Errorf("main(%q) = true, want false", content)
		}
	}
}

func TestDigitSeparators(t *testing.T) {
	for _, num := range []string{"1'000", "0xAB'CD", "0b1010'0101", "1'000'000ull", "3.141'59f", "1'0e+1'0", ".5'0", "0x1p-1'0"} {
		content := "int n = " + num + ";\n#include \"lib.h\"\n"
		if got := lex([]byte(content)).quoted; !reflect.DeepEqual(got, []string{"lib.h"}) {
			t.Errorf("quoted includes(%q) = %v, want [lib.h]", content, got)
		}
	}
	for _, content := range []string{
		"int n = 1'000;\nint main() { return 0; }\nchar c = 'x';\n",
		"int n = 1'000; int main() {}",
		"double d = .5'0; int main() {}",
	} {
		if !lex([]byte(content)).main {
			t.Errorf("main(%q) = false, want true", content)
		}
	}
	if !lex([]byte("auto c = u8'a'; int main() {}")).main {
		t.Error("main read u8'a' as a number")
	}
	if got := lex([]byte("char c = u'\"';\n#include \"real.h\"")).quoted; !reflect.DeepEqual(got, []string{"real.h"}) {
		t.Errorf("prefixed char literal: %v", got)
	}
}

func TestMalformedIncludesAndLiteralBoundaries(t *testing.T) {
	for _, inert := range []string{
		"#", "#include", "#include MACRO", "#included \"fake.h\"", "int x; #include \"fake.h\"",
		"#include \"unterminated", "#include <unterminated", "#include \"\"", "/* unterminated\n#include \"fake.h\"",
		"\"unterminated\n", "'unterminated", "\"escaped\\\"quote\"", `'\''`, "R\"tag(\n#include \"fake.h\"\n)tag\"",
	} {
		if got := lex([]byte(inert)).quoted; len(got) != 0 {
			t.Errorf("inert %q: %v", inert, got)
		}
	}
	for directive, want := range map[string]string{"# include \\\n\"path/real.h\"": "path/real.h", "#\tinclude\\\r\n \"real.h\"": "real.h", " \t#\tinclude \"dir/real.h\"": "dir/real.h"} {
		if got := lex([]byte(directive)).quoted; !reflect.DeepEqual(got, []string{want}) {
			t.Errorf("continued %q: %v, want [%s]", directive, got, want)
		}
	}
	if got := lex([]byte("char c = 'a\n#include \"real.h\"")).quoted; !reflect.DeepEqual(got, []string{"real.h"}) {
		t.Errorf("unterminated char at newline: %v", got)
	}
	if !lex([]byte("char c = 'a\nint main() {}")).main {
		t.Error("unterminated char masked the next line")
	}
	for _, literal := range []string{"/* main( unterminated", "\"main( unterminated\n", "'main( unterminated", "R\"main(\"", "\"escaped\\\" main(\"", `'\''`} {
		if lex([]byte(literal)).main {
			t.Errorf("literal main: %q", literal)
		}
	}
}

func TestScannerIncludeKeywordBoundary(t *testing.T) {
	got := scanLex([]byte("#included \"fake.h\"\n#include_next <fake.h>\n#include\"real.h\"\n#  include<sys.h>\n"))
	if !reflect.DeepEqual(got.quoted, []string{"real.h"}) || !reflect.DeepEqual(got.systems, []SystemInclude{{Path: "sys.h"}}) {
		t.Errorf("quoted = %v, systems = %v, want [real.h] and [sys.h]", got.quoted, got.systems)
	}
}

func TestUnparsableSourceUsesTheScanner(t *testing.T) {
	for _, src := range []string{
		"char c = 'a\n#include \"real.h\"\n#include <jni.h>\nint main() {}\n",
		"auto s = xu8R\"x(\n#include \"real.h\"\n#include <jni.h>\n)x\";\nint main() {}\n",
	} {
		tree := treesitter.Parse(cpp.Language(), []byte(src))
		rejected := tree.HasError
		tree.Release()
		if !rejected {
			t.Errorf("tree-sitter parses %q cleanly, so it does not reach the scanner", src)
		}
		got := lex([]byte(src))
		if !reflect.DeepEqual(got, scanLex([]byte(src))) {
			t.Errorf("lex(%q) = %+v, want the scanner result", src, got)
		}
		if !reflect.DeepEqual(got.quoted, []string{"real.h"}) {
			t.Errorf("lex(%q) quoted = %v, want [real.h]", src, got.quoted)
		}
		if !reflect.DeepEqual(got.systems, []SystemInclude{{Path: "jni.h"}}) {
			t.Errorf("lex(%q) systems = %v, want [jni.h]", src, got.systems)
		}
		if !got.main {
			t.Errorf("lex(%q) main = false, want true", src)
		}
	}
}

func TestLexSourceSharedWalk(t *testing.T) {
	for _, c := range []struct {
		in           string
		wantIncludes []string
		wantMain     bool
	}{
		{"#include <main(x).h>", nil, false},
		{"#include \"main(.h\"", []string{"main(.h"}, false},
		{"int n = 1'000;\n#include \"a.h\"\nint main(){}", []string{"a.h"}, true},
		{"char c = 'a\n#include \"a.h\"\nint main(){}", []string{"a.h"}, true},
		{"u8R\"x(\n#include \"f.h\"\nint main(){}\n)x\"", nil, false},
		{"/* x\n#include \"f.h\" int main(){}", nil, false},
		{"int x; #include \"main(.h\"", nil, false},
	} {
		got := lex([]byte(c.in)).quoted
		if len(got) != len(c.wantIncludes) || (len(got) > 0 && !reflect.DeepEqual(got, c.wantIncludes)) {
			t.Errorf("quoted includes(%q) = %v, want %v", c.in, got, c.wantIncludes)
		}
		if gotMain := lex([]byte(c.in)).main; gotMain != c.wantMain {
			t.Errorf("main(%q) = %v, want %v", c.in, gotMain, c.wantMain)
		}
	}
	in := "int a; // c\n#include \\\n\"x/y.h\"\r\n/* b\nc */ char s[] = \"q\";\nR\"(\n)\" 'z';\n"
	joined := "int a; // c\n#include  \"x/y.h\"\r\n/* b\nc */ char s[] = \"q\";\nR\"(\n)\" 'z';\n"
	l := lex([]byte(in))
	code, includes := l.code, l.quoted
	if !reflect.DeepEqual(includes, []string{"x/y.h"}) {
		t.Errorf("quoted includes = %v, want [x/y.h]", includes)
	}
	if len(code) != len(joined) {
		t.Fatalf("len(code) = %d, want %d", len(code), len(joined))
	}
	for k := range joined {
		if (joined[k] == '\n') != (code[k] == '\n') {
			t.Errorf("newline mismatch at %d", k)
		}
	}
	if want := "int a;     \n                 \r\n    \n     char s[] =    ;\n   \n      ;\n"; string(code) != want {
		t.Errorf("lex code = %q, want %q", code, want)
	}
}

func TestParseSystemIncludesConditions(t *testing.T) {
	in := `#ifndef DEMO_H
#define DEMO_H
#include <stdio.h>
#include "local.h"
// #include <android/fake.h>
const char* s = R"(
#include <android/raw.h>
)";
#ifdef __ANDROID__
#include <android/log.h>
#else
#include <android/else.h>
#endif
#if defined(FOO)
#include <foo.h>
#elif defined(__ANDROID_API__)
#include <android/elif.h>
#endif
#include <android/native_activity.h>
#endif
`
	want := []SystemInclude{
		{Path: "stdio.h"},
		{Path: "android/log.h", Conditional: true},
		{Path: "android/else.h", Conditional: true},
		{Path: "foo.h", Conditional: true},
		{Path: "android/elif.h", Conditional: true},
		{Path: "android/native_activity.h"},
	}
	for name, src := range map[string]string{"parsed": in, "scanned": in + "char c = 'a\n"} {
		got := lex([]byte(src))
		if !reflect.DeepEqual(got.systems, want) {
			t.Errorf("%s: system includes = %+v, want %+v", name, got.systems, want)
		}
		if !reflect.DeepEqual(got.quoted, []string{"local.h"}) {
			t.Errorf("%s: quoted includes = %v, want [local.h]", name, got.quoted)
		}
	}
}

func TestDefinesAndroidEntry(t *testing.T) {
	for _, c := range []struct {
		in   string
		want bool
	}{
		{"void ANativeActivity_onCreate(ANativeActivity* a, void* s, size_t n) {\n}\n", true},
		{"JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM* vm, void* r)\n{\n  return 0;\n}\n", true},
		{"extern \"C\" jstring Java_org_example_Bridge_greet(JNIEnv* env, jobject) { return 0; }\n", true},
		{"void ANativeActivity_onCreate(ANativeActivity* a, void* s, size_t n);\n", false},
		{"jint JNI_OnLoad(JavaVM* vm, void* r);\n", false},
		{"// void JNI_OnLoad(JavaVM* vm) {}\n", false},
		{"const char* s = \"Java_x() {}\";\n", false},
		{"void MyJava_x() {}\n", false},
	} {
		if got := lex([]byte(c.in)).definesAndroidEntry(); got != c.want {
			t.Errorf("definesAndroidEntry(%q) = %v, want %v", c.in, got, c.want)
		}
	}
}

func TestIsQtInclude(t *testing.T) {
	for path, want := range map[string]bool{
		"QtCore/QString": true,
		"QtWidgets":      true,
		"QString":        false,
		"qt/x.h":         false,
		"Qtx/y":          false,
	} {
		if got := IsQtInclude(path); got != want {
			t.Errorf("IsQtInclude(%q) = %v, want %v", path, got, want)
		}
	}
}

func TestLexCacheReusesLexedContent(t *testing.T) {
	content := []byte("#include \"a.h\"\n")
	seen := lexed{quoted: []string{"seen.h"}}
	parsed := lexCache{string(content): seen}
	if got := parsed.get(append([]byte(nil), content...)); !reflect.DeepEqual(got, seen) {
		t.Errorf("get = %+v, want the entry already lexed for that content", got)
	}
	fresh := []byte("#include \"b.h\"\n")
	if got, want := parsed.get(fresh), lex(fresh); !reflect.DeepEqual(got, want) {
		t.Errorf("get = %+v, want %+v", got, want)
	}
	if got := parsed[string(fresh)]; !reflect.DeepEqual(got, lex(fresh)) {
		t.Errorf("cache entry = %+v, want the lexed content stored", got)
	}
}
