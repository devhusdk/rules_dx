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
	if got, err := fixture.ParsedPackage(Parse([]byte("class Demo\n"))); err != nil || got != "" {
		t.Errorf("package default = %q, %v; want empty", got, err)
	}
	if _, err := fixture.ParsedPackage(Parse([]byte("package a\npackage b\n"))); err == nil {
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

func TestParseReportsPackageMainAndImports(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.Widget\n\nfun main() {}\n"))
	if got.Package != "demo" || got.PackageErr != nil || !got.Main || !reflect.DeepEqual(got.Imports, []string{"com.example.Widget"}) {
		t.Errorf("Parse = %+v", got)
	}
	if got := Parse([]byte("package a\npackage b\n")); got.PackageErr == nil || got.Main {
		t.Errorf("Parse duplicate package = %+v, want a package error", got)
	}
}
