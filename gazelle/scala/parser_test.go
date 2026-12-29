package scala

import (
	"reflect"
	"slices"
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

func TestParseImportsBraceSelectors(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.{Widget, Gadget}\nimport com.other.{Tool}; import com.more.Thing\n")).Imports
	want := []string{"com.example.Gadget", "com.example.Widget", "com.more.Thing", "com.other.Tool"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsUnderscoreWildcard(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport a.b._\nimport c.D.{_}\n")).Imports
	want := []string{"a.b.*", "c.D.*"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsScala3StarAndGiven(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport a.B.*\nimport a.C.given\nimport a.D.{given, *}\nimport a.E.{given Ord[Int, String]}\nimport a.F.given Ord[Int]\n")).Imports
	want := []string{"a.B.*", "a.C.*", "a.D.*", "a.E.*", "a.F.*"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsRenameAndHide(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport a.{A => B}\nimport a.{C as D}\nimport b.{E => _, _}\nimport c.{F => _}\n")).Imports
	want := []string{"a.A", "a.C", "b.*"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsMultilineBraces(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.{\n  Widget,\n  // Commented,\n  Gadget => G\n}\nimport com.example.Tail\n")).Imports
	want := []string{"com.example.Gadget", "com.example.Tail", "com.example.Widget"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsStdlibSelectors(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport scala.collection.mutable.{Map => MMap, Set}\nimport java.util.{List, Map => JMap}\n")).Imports
	want := []string{"java.util.List", "java.util.Map", "scala.collection.mutable.Map", "scala.collection.mutable.Set"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsCommaImporters(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport a.B, c.d._, e.{F, G}\n")).Imports
	want := []string{"a.B", "c.d.*", "e.F", "e.G"}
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
}

func TestDefinesMain(t *testing.T) {
	if Parse([]byte("package demo\n\ndef main() {}\n")).Main {
		t.Error("DefinesMain matched a main without args")
	}
	if Parse([]byte("package demo\n\nclass Demo {\n  // def main()\n}\n")).Main {
		t.Error("DefinesMain matched a commented main")
	}
	if Parse([]byte("package demo\n\nclass Demo {\n  def hello(): String { return \"x\" }\n}\n")).Main {
		t.Error("DefinesMain matched a library source")
	}
}

func TestDefinesMainScala3(t *testing.T) {
	for _, src := range []string{"@main def run() = ()", "@main\ndef run() = ()", "object App extends App { }", "object M extends scala.App", "object M extends _root_.scala.App", "object O extends Foo with App", "object M extends IOApp", "object M extends IOApp.Simple", "object M extends cats.effect.IOApp.Simple", "object M extends _root_.cats.effect.IOApp", "object M extends ResourceApp.Forever", "object M extends ZIOAppDefault", "object M extends zio.ZIOAppDefault", "object O { def main(args: Array[String]) = () }", "package a {\n  object O { def main(args: Array[String]) = () }\n}"} {
		if !Parse([]byte(src)).Main {
			t.Errorf("Parse(%q).Main = false, want true", src)
		}
	}
	for _, src := range []string{"class A extends AppConfig", "class M extends IOApp", "object M extends other.IOApp", "object M extends IOApp.Other", "@mainly def run() = ()", "// @main def run()\nclass A", "val s = \"extends App\"", "/* @main def x */ class A"} {
		if Parse([]byte(src)).Main {
			t.Errorf("Parse(%q).Main = true, want false", src)
		}
	}
}

func TestIsStdLib(t *testing.T) {
	for _, imp := range []string{"scala.collection.immutable.List", "scala.collection.mutable.Map", "scala.concurrent.Future", "scala.math.max", "scala.Option", "scala.collection", "java.util.List", "java.util", "javax.swing.JFrame", "javax.xml.parsers.DocumentBuilder", "jdk.internal.Foo", "org.w3c.dom.Node", "org.xml.sax.Parser", "scala.language.implicitConversions", "scala.language.postfixOps", "scala.language.higherKinds", "scala.language.experimental.macros", "scala.util.chaining.scalaUtilChainingOps", "scala.Predef.ArrowAssoc", "scala.Predef.augmentString", "scala.quoted.Expr", "scala.quoted.Quotes", "scala.quoted", "scala.quoted.runtime.Expr", "scala.deriving.Mirror", "scala.compiletime.erasedValue", "scala.compiletime.ops.int.+", "scala.compiletime.ops.string.Length", "scala.util.boundary.break", "scala.util.boundary", "scala.runtime.coverage.Invoker", "scala.annotation.internal.Child", "scala.languageFeature.experimental.macros"} {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
	for _, imp := range []string{"com.example.Widget", "Widget", "javax.inject.Inject", "javax.servlet.Servlet", "javax.annotation.Nullable", "javax.xml.bind.JAXBContext", "javafx.application.Application", "javaxfoo.Bar", "com.sun.jna.Native", "sun.foo.Bar", "scala.xml.Elem", "scala.quotedx.Foo", "scala.xml", "scala.util.parsing.combinator.Parsers", "scala.util.parsing", "scala.collection.parallel.CollectionConverters", "scala.collection.parallel", "scala.reflect.runtime.universe", "scala.reflect.runtime", "org.scalatest.funsuite.AnyFunSuite"} {
		if IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = true, want false", imp)
		}
	}
}

func TestScalaFeatureImportsAreStdLib(t *testing.T) {
	src := "package demo\nimport scala.language.implicitConversions\nimport scala.language.{higherKinds, postfixOps}\nimport scala.util.chaining.scalaUtilChainingOps\nimport scala.util.chaining._\n"
	for _, imp := range Parse([]byte(src)).Imports {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
}

func TestScala3LibraryImportsAreStdLib(t *testing.T) {
	src := "package demo\nimport scala.quoted.{Expr, Quotes}\nimport scala.quoted.*\nimport scala.deriving.Mirror\nimport scala.compiletime.ops.int.*\nimport scala.util.boundary\nimport scala.util.boundary.break\n"
	for _, imp := range Parse([]byte(src)).Imports {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
}

func TestParsePackageChained(t *testing.T) {
	for _, src := range []string{"package com.example\npackage demo\n", "package com.example;\npackage demo;\n"} {
		if got, err := fixture.ParsedPackage(Parse([]byte(src))); err != nil || got != "com.example.demo" {
			t.Errorf("package(%q) = %q, %v; want com.example.demo", src, got, err)
		}
	}
}

func TestParsePackageBlock(t *testing.T) {
	if got, err := fixture.ParsedPackage(Parse([]byte("package demo {\n  class X\n}\n"))); err != nil || got != "demo" {
		t.Errorf("block = %q, %v; want demo", got, err)
	}
	if got, err := fixture.ParsedPackage(Parse([]byte("package a {\n  package b {\n  }\n}\n"))); err != nil || got != "a.b" {
		t.Errorf("nested = %q, %v; want a.b", got, err)
	}
}

func TestParsePackageSeparateFails(t *testing.T) {
	for _, src := range []string{"package a {}\npackage b {}\n", "package a\nclass X\npackage b\n", "package a { class X }\npackage b\n"} {
		if _, err := fixture.ParsedPackage(Parse([]byte(src))); err == nil || err.Error() != "scala: separate package clauses a, b" {
			t.Errorf("package(%q) error = %v", src, err)
		}
	}
}

func TestParsePackageObjectIgnored(t *testing.T) {
	if got, err := fixture.ParsedPackage(Parse([]byte("package demo\npackage object util {\n}\n"))); err != nil || got != "demo" {
		t.Errorf("package = %q, %v; want demo", got, err)
	}
}

func TestNestedBlockCommentInert(t *testing.T) {
	if got := Parse([]byte("/* outer /* inner */\nimport com.acme.Secret\n*/\npackage app\n")).Imports; len(got) != 0 {
		t.Errorf("ParseImports = %v, want none", got)
	}
	if Parse([]byte("/* a /* b */\ndef main() = 0\n*/\n")).Main {
		t.Error("DefinesMain matched a main inside a nested comment")
	}
}

func TestParsePackageSameLine(t *testing.T) {
	if got, err := fixture.ParsedPackage(Parse([]byte("package a; package b\nclass X\n"))); err != nil || got != "a.b" {
		t.Errorf("package = %q, %v; want a.b", got, err)
	}
}

func TestParseImportsTreeSitterShapes(t *testing.T) {
	tests := []struct {
		name, src string
		want      []string
	}{
		{"interpolated string inert", "import a.B\nobject O { val s = s\"import x.Y ${1}\" }\n", []string{"a.B"}},
		{"block local import", "import a.B\nobject O { def f() = { import loc.L; 1 } }\n", []string{"a.B", "loc.L"}},
		{"truncated import", "import a.B\nimport c.D\nimport e.", []string{"a.B", "c.D"}},
		{"unclosed string after imports", "package p\nimport a.B\nimport c.D\nobject O { val s = \"oops\n", []string{"a.B", "c.D"}},
		{"given selector", "import x.{given Foo, Y}\n", []string{"x.*", "x.Y"}},
		{"hide with as", "import x.{Y as _, Z as W}\n", []string{"x.Z"}},
		{"export", "package p\nexport a.b.C\nexport d.e.{F, G}\n", []string{"a.b.C", "d.e.F", "d.e.G"}},
		{"export of a member value", "class Copier(printer: Printer) { export printer.status }\n", nil},
		{"export through an import", "import a.b.Ops\nobject Api { export Ops.run }\n", []string{"a.b.Ops", "a.b.Ops.run"}},
		{"comment between segments", "import a./*c*/B\n", []string{"a.B"}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := Parse([]byte(tt.src)).Imports; !reflect.DeepEqual(got, tt.want) {
				t.Errorf("ParseImports = %v, want %v", got, tt.want)
			}
		})
	}
}

func TestDefinesMainScalaNotEntry(t *testing.T) {
	for _, src := range []string{
		"class C extends App",
		"object O { class Q { def main(args: Array[String]) = () } }",
		"trait T { def main(args: Array[String]): Unit }",
		"object O { def main(args: Array[Int]) = () }",
	} {
		if Parse([]byte(src)).Main {
			t.Errorf("Parse(%q).Main = true, want false", src)
		}
	}
}

func TestParseImportsRootPrefix(t *testing.T) {
	cases := []struct {
		src  string
		want []string
	}{
		{"import _root_.a.B", []string{"a.B"}},
		{"import _root_.a.{B, C}", []string{"a.B", "a.C"}},
		{"import _root_.a._", []string{"a.*"}},
		{"import _root_.a.{B => X}", []string{"a.B"}},
		{"import _root_.scala.collection.mutable", []string{"scala.collection.mutable"}},
		{"import a._root_.B", []string{"a._root_.B"}},
	}
	for _, c := range cases {
		got := Parse([]byte("package demo\n\n" + c.src + "\n")).Imports
		if !reflect.DeepEqual(got, c.want) {
			t.Errorf("%s: ParseImports = %v, want %v", c.src, got, c.want)
		}
	}
}

func TestParseMainClass(t *testing.T) {
	for _, tc := range []struct{ src, want string }{
		{"package a.b\nobject O { def main(args: Array[String]): Unit = () }\n", "a.b.O"},
		{"package a\npackage b\nobject O extends App\n", "a.b.O"},
		{"package a {\n  package b {\n    object O { def main(args: Array[String]): Unit = () }\n  }\n}\n", "a.b.O"},
		{"package a\n@main def run(): Unit = ()\n", "a.run"},
		{"package a\nobject O {\n  @main def run(): Unit = ()\n}\n", "a.run"},
		{"object A\nobject B extends App\nobject C extends App\n", "B"},
	} {
		got := Parse([]byte(tc.src))
		if !got.Main || got.MainClass != tc.want {
			t.Errorf("Parse(%q) = %v %q, want class %q", tc.src, got.Main, got.MainClass, tc.want)
		}
	}
	for _, src := range []string{
		"object O { private def main(args: Array[String]): Unit = () }",
		"object O { def main(args: Array[String]): Int = 0 }",
		"object O { object P { def main(args: Array[String]): Unit = () } }",
		"def main(args: Array[String]) = ()\n",
		"object O { def main(args: Array[String], n: Int) = () }",
	} {
		if Parse([]byte(src)).Main {
			t.Errorf("Parse(%q).Main = true, want false", src)
		}
	}
}

func TestParseReportsPackageMainAndImports(t *testing.T) {
	got := Parse([]byte("package demo\n\nimport com.example.Widget\n\nobject App {\n  def main(args: Array[String]): Unit = {}\n}\n"))
	if got.Package != "demo" || got.PackageErr != nil || !got.Main || !reflect.DeepEqual(got.Imports, []string{"com.example.Widget"}) {
		t.Errorf("Parse = %+v", got)
	}
	if duplicate := Parse([]byte("package a {}\npackage b {}\n")); duplicate.PackageErr == nil || duplicate.Main {
		t.Errorf("Parse separate packages = %+v, want a package error", duplicate)
	}
}

func TestParseImportsSkipsNamesBoundInTheFile(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"parameter", "class C { def f(builder: B) = { import builder._; 1 } }"},
		{"class parameter", "class C(builder: B) { import builder._ }"},
		{"value", "object O { def f() = { val setup = 1; import setup._; 2 } }"},
		{"later value", "object O { import setup._; val setup = 1 }"},
		{"value pattern", "object O { val (setup, other) = f; import setup._ }"},
		{"two values", "object O { val setup, other = f; import other._ }"},
		{"abstract value", "trait O { val setup: S; import setup._ }"},
		{"variable", "object O { var setup = 1; import setup._ }"},
		{"lambda", "object O { xs.map { setup => import setup._; 1 } }"},
		{"typed lambda", "object O { xs.map { (setup: S) => import setup._; 1 } }"},
		{"case", "object O { x match { case Foo(setup) => import setup._; 1 } }"},
		{"for", "object O { for (setup <- xs) { import setup._ } }"},
		{"self type", "trait T { self => import self._ }"},
		{"this", "class C { val setup = 1; import this.setup._ }"},
		{"object below", "class C { import Kinds._ }\nobject Kinds"},
		{"quoted", "object O { val `my name` = 1; import `my name`._ }"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := Parse([]byte("package demo\n" + tc.src + "\n")).Imports; len(got) != 0 {
				t.Errorf("imports = %v, want none", got)
			}
		})
	}
}

func TestParseImportsKeepsNamesBoundElsewhere(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"other function", "object O { def f(setup: S) = 1; def g() = { import setup._; 1 } }"},
		{"other object", "object P { val setup = 1 }\nobject O { import setup._ }"},
		{"stable pattern", "object O { x match { case Setup => import setup._; 1 } }"},
		{"extractor", "object O { x match { case setup.Foo(y) => import setup._; 1 } }"},
		{"rooted", "object O { val setup = 1; import _root_.setup._ }"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := Parse([]byte("package demo\n" + tc.src + "\n")).Imports; !slices.Contains(got, "setup.*") {
				t.Errorf("imports = %v, want setup.* in them", got)
			}
		})
	}
}

func TestParseImportsExpandsImportedNames(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		want      []string
	}{
		{"object", "import a.b.C\nimport C._", []string{"a.b.C", "a.b.C.*"}},
		{"rename", "import a.{b => x}\nimport x.D", []string{"a.b", "a.b.D"}},
		{"chain", "import a.b\nimport b.c\nimport c.D", []string{"a.b", "a.b.c", "a.b.c.D"}},
		{"same declaration", "import a.b, b.C", []string{"a.b", "a.b.C"}},
		{"hidden", "import a.{b => _}\nimport b.C", []string{"b.C"}},
		{"later import", "import b.C\nimport a.b", []string{"a.b", "b.C"}},
		{"nearest wins", "import a.x\nobject O { val x = 1; import x._ }", []string{"a.x"}},
		{"inner scope only", "object O { import a.x }\nobject P { import x.Y }", []string{"a.x", "x.Y"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := Parse([]byte("package demo\n" + tc.src + "\n")).Imports; !reflect.DeepEqual(got, tc.want) {
				t.Errorf("imports = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestParseFindsClassesNamedInFull(t *testing.T) {
	src := `package demo
import a.b.Imported
class App extends munit.FunSuite with c.d.Base[e.Arg] {
  val made = new f.g.Made()
  val n = h.i.Tool.run("j.k.Text")
  // l.m.Comment
}
`
	want := map[string]bool{"munit.FunSuite": true, "c.d.Base": true, "e.Arg": true, "f.g.Made": true, "h.i.Tool": true}
	if got := Parse([]byte(src)).Conditional; !reflect.DeepEqual(got, want) {
		t.Errorf("conditional = %v, want %v", got, want)
	}
}
