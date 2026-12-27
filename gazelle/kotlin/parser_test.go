package kotlin

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestParseImportsSingleType(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.Widget\nimport java.util.List\n")).Imports
	want := []string{"com.example.Widget", "java.util.List"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsAliasAndOnDemand(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.Widget as W\nimport com.example.*\n")).Imports
	want := []string{"com.example.*", "com.example.Widget"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsWildcardStaysQualified(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport kotlinx.coroutines.*\nimport java.util.*\nimport kotlin.collections.*\n")).Imports
	want := []string{"java.util", "kotlin.collections", "kotlinx.coroutines.*"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsCommentsAndStringsInert(t *testing.T) {
	got := Parse([]byte("package demo\n\n// import com.fake.Commented\n/* import com.fake.Blocked */\nimport java.util.List\n\nval s = \"import com.fake.Literal\"\n")).Imports
	want := []string{"java.util.List"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsDedupedSorted(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.Zeta\nimport com.example.Alpha\nimport com.example.Zeta\n")).Imports
	want := []string{"com.example.Alpha", "com.example.Zeta"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParsePackage(t *testing.T) {
	got, err := fixture.ParsedPackage(Parse([]byte("package com.example.demo\n\nclass Demo\n")))
	if err != nil || got != "com.example.demo" {
		t.Errorf("package = %q, %v; want com.example.demo", got, err)
	}
	if pkg, parsedErr := fixture.ParsedPackage(Parse([]byte("class Demo\n"))); parsedErr != nil || pkg != "" {
		t.Errorf("package default = %q, %v; want empty", pkg, parsedErr)
	}
	if _, parsedErr := fixture.ParsedPackage(Parse([]byte("package a\npackage b\n"))); parsedErr == nil {
		t.Fatal("Parse succeeded on duplicate package clauses")
	}
}

func TestDefinesMain(t *testing.T) {
	if !Parse([]byte("package demo\n\nfun main() {}\n")).Main {
		t.Error("DefinesMain missed a main function")
	}
	if !Parse([]byte("package demo\n\nfun main(args: Array<String>) {}\n")).Main {
		t.Error("DefinesMain missed a main function with args")
	}
	if Parse([]byte("package demo\n\nclass Demo {\n  // fun main()\n}\n")).Main {
		t.Error("DefinesMain matched a commented main")
	}
	if Parse([]byte("package demo\n\nclass Demo {\n  fun hello(): String { return \"x\" }\n}\n")).Main {
		t.Error("DefinesMain matched a library source")
	}
}

func TestIsStdLib(t *testing.T) {
	for _, imp := range []string{"kotlin.collections.List", "kotlin.io.println", "kotlin.math.sqrt", "kotlin.collections", "kotlin.Int", "kotlin.text.Regex.Companion", "kotlin.native.concurrent.ThreadLocal", "java.util.List", "java.util", "javax.swing.JFrame", "javax.xml.parsers.DocumentBuilder", "jdk.internal.Foo", "org.w3c.dom.Node", "org.xml.sax.Parser"} {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
	for _, imp := range []string{"com.example.Widget", "Widget", "javax.inject.Inject", "javax.servlet.Servlet", "javax.annotation.Nullable", "javax.xml.bind.JAXBContext", "javafx.application.Application", "javaxfoo.Bar", "com.sun.jna.Native", "sun.foo.Bar", "kotlinx.coroutines.runBlocking", "kotlinx.serialization.Serializable", "kotlin.test.assertEquals", "kotlin.test", "kotlin.reflect.full.memberProperties", "kotlin.reflect.full", "kotlin.script.experimental.api.Foo", "org.jetbrains.annotations.NotNull"} {
		if IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = true, want false", imp)
		}
	}
}

func TestNestedBlockCommentInert(t *testing.T) {
	if got := Parse([]byte("/* outer /* inner */\nimport com.acme.Secret\n*/\npackage app\n")).Imports; len(got) != 0 {
		t.Errorf("ParseImports = %v, want none", got)
	}
	if Parse([]byte("/* a /* b */\nfun main() = 0\n*/\n")).Main {
		t.Error("DefinesMain matched a main inside a nested comment")
	}
}

func TestParseImportsTreeSitterShapes(t *testing.T) {
	tests := []struct {
		name, src string
		want      []string
	}{
		{"two imports on one line", "import a.B; import c.D\n", []string{"a.B", "c.D"}},
		{"backticked segments", "import `foo bar`.Baz\nimport a.`when`.C\n", []string{"a.when.C", "foo bar.Baz"}},
		{"string template inert", "import a.B\nval s = \"import x.Y $x ${y}\"\n", []string{"a.B"}},
		{"raw string inert", "import a.B\nval s = \"\"\"\nimport x.Y\n\"\"\"\n", []string{"a.B"}},
		{"comment between segments", "import a./*c*/B\n", []string{"a.B"}},
		{"alias and wildcard", "import a.B as C\nimport d.e.*\n", []string{"a.B", "d.e.*"}},
		{"truncated import", "import a.B\nimport c.D\nimport e.", []string{"a.B", "c.D"}},
		{"unclosed string after imports", "package p\nimport a.B\nimport c.D\nfun f() { val s = \"oops\n", []string{"a.B", "c.D"}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := Parse([]byte(tt.src)).Imports; !reflect.DeepEqual(got, tt.want) {
				t.Errorf("ParseImports = %v, want %v", got, tt.want)
			}
		})
	}
}

func TestDefinesMainNested(t *testing.T) {
	if !Parse([]byte("class A {\n  companion object {\n    @JvmStatic fun main(args: Array<String>) {}\n  }\n}\n")).Main {
		t.Error("DefinesMain missed a nested main")
	}
}

func TestDefinesMainKotlinEntry(t *testing.T) {
	for _, src := range []string{
		"object O {\n  @JvmStatic fun main(args: Array<String>) {}\n}\n",
		"object O {\n  @kotlin.jvm.JvmStatic fun main(args: Array<String>) {}\n}\n",
	} {
		if !Parse([]byte(src)).Main {
			t.Errorf("Parse(%q).Main = false, want true", src)
		}
	}
	for _, src := range []string{
		"class C {\n  fun main() {}\n}\n",
		"object O {\n  fun main() {}\n}\n",
		"fun Foo.main() {}\n",
	} {
		if Parse([]byte(src)).Main {
			t.Errorf("Parse(%q).Main = true, want false", src)
		}
	}
}

func TestParseMainClass(t *testing.T) {
	for _, tc := range []struct{ src, want string }{
		{"package a.b\nfun main() {}\n", ""},
		{"fun main(vararg args: String): Unit = println()\n", ""},
		{"suspend fun main(args: Array<out String>) {}\n", ""},
		{"@file:JvmName(\"Cli\")\npackage a.b\nfun main() {}\n", "a.b.Cli"},
		{"package a\nobject O {\n  @JvmStatic fun main(args: Array<String>) {}\n}\n", "a.O"},
		{"package a\nclass A {\n  companion object {\n    @JvmStatic fun main(args: Array<String>) {}\n  }\n}\n", "a.A"},
		{"class A {\n  object O {\n    @JvmStatic fun main(args: Array<String>) {}\n  }\n}\n", "A$O"},
		{"package a\nclass A {\n  object O {\n    @JvmStatic fun main(args: Array<String>) {}\n  }\n}\nobject B {\n  @JvmStatic fun main(args: Array<String>) {}\n}\n", "a.B"},
		{"package a\nobject O {\n  @JvmStatic fun main(args: Array<String>) {}\n}\nfun main() {}\n", ""},
		{"package a\ninternal fun main() {}\n", ""},
		{"@JvmName(\"main\") fun main(args: Array<String>) {}\n", ""},
	} {
		got := Parse([]byte(tc.src))
		if !got.Main || got.MainClass != tc.want {
			t.Errorf("Parse(%q) = %v %q, want class %q", tc.src, got.Main, got.MainClass, tc.want)
		}
	}
	for _, src := range []string{
		"private fun main() {}\n",
		"fun main(name: String) {}\n",
		"fun main(): Int = 0\n",
		"fun <T> main() {}\n",
		"fun main(args: Array<Int>) {}\n",
		"fun run() {\n  fun main() {}\n}\n",
		"const val NAME = \"Cli\"\n@file:JvmName(NAME)\nfun helper() {}\n",
		"@file:JvmName(NAME)\npackage a\nfun main() {}\n",
		"class C {\n  @JvmStatic fun main(args: Array<String>) {}\n}\n",
		"object O {\n  @JvmStatic internal fun main(args: Array<String>) {}\n}\n",
		"@JvmName(\"run\") fun main(args: Array<String>) {}\n",
		"@kotlin.jvm.JvmName(name = \"run\") fun main(args: Array<String>) {}\n",
		"@JvmName(NAME) fun main(args: Array<String>) {}\n",
		"object O {\n  @JvmStatic @JvmName(\"run\") fun main(args: Array<String>) {}\n}\n",
	} {
		if Parse([]byte(src)).Main {
			t.Errorf("Parse(%q).Main = true, want false", src)
		}
	}
}

func TestFileClass(t *testing.T) {
	for stem, want := range map[string]string{"Main": "MainKt", "main": "MainKt", "my-tool": "My_toolKt", "a.b": "A_bKt", "2d": "_2dKt", "_x": "_xKt", "": "_Kt"} {
		if got := fileClass(stem); got != want {
			t.Errorf("fileClass(%q) = %q, want %q", stem, got, want)
		}
	}
}

func TestParseFileFacade(t *testing.T) {
	for _, tc := range []struct {
		src    string
		facade bool
		name   string
	}{
		{"package a\nfun open() {}\n", true, ""},
		{"package a\nval greeting = \"hello\"\n", true, ""},
		{"@file:JvmName(\"Texts\")\npackage a\nfun open() {}\n", true, "Texts"},
		{"@file:JvmName(NAME)\npackage a\nfun open() {}\n", false, ""},
		{"package a\nclass Reader {\n  fun open() {}\n}\n", false, ""},
	} {
		if got := Parse([]byte(tc.src)); got.Facade != tc.facade || got.FacadeName != tc.name {
			t.Errorf("Parse(%q) facade = %v %q, want %v %q", tc.src, got.Facade, got.FacadeName, tc.facade, tc.name)
		}
	}
}

func TestParseReportsPackageMainAndImports(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.Widget\n\nfun main() {}\n"))
	if got.Package != "demo" || got.PackageErr != nil || !got.Main || !reflect.DeepEqual(got.Imports, []string{"com.example.Widget"}) {
		t.Errorf("Parse = %+v", got)
	}
	if duplicate := Parse([]byte("package a\npackage b\n")); duplicate.PackageErr == nil || duplicate.Main {
		t.Errorf("Parse duplicate package = %+v, want a package error", duplicate)
	}
}

func TestParseFindsClassesNamedInFull(t *testing.T) {
	src := `package demo
import a.b.Imported
class App : c.d.Base<e.Arg>() {
  val made = f.g.Made()
  val n = h.i.Tool.run("j.k.Text")
  // l.m.Comment
}
`
	want := map[string]bool{"c.d.Base": true, "e.Arg": true, "f.g.Made": true, "h.i.Tool": true}
	if got := Parse([]byte(src)).Conditional; !reflect.DeepEqual(got, want) {
		t.Errorf("conditional = %v, want %v", got, want)
	}
}
