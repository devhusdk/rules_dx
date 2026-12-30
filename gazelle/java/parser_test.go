package java

import (
	"reflect"
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestParseImportsSingleType(t *testing.T) {
	got := Parse([]byte("package demo;\n\nimport com.example.Widget;\nimport java.util.List;\n")).Imports
	want := []string{"com.example.Widget", "java.util.List"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsStaticAndOnDemand(t *testing.T) {
	got := Parse([]byte("package demo;\n\nimport static com.example.Widget.create;\nimport com.example.*;\n")).Imports
	want := []string{"com.example.*", "com.example.Widget"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsCommentsAndStringsInert(t *testing.T) {
	got := Parse([]byte("package demo;\n\n// import com.fake.Commented;\n/* import com.fake.Blocked; */\nimport java.util.List;\n\nString s = \"import com.fake.Literal;\";\n")).Imports
	want := []string{"java.util.List"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsDedupedSorted(t *testing.T) {
	got := Parse([]byte("package demo;\n\nimport com.example.Zeta;\nimport com.example.Alpha;\nimport com.example.Zeta;\n")).Imports
	want := []string{"com.example.Alpha", "com.example.Zeta"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParsePackage(t *testing.T) {
	got, err := fixture.ParsedPackage(Parse([]byte("package com.example.demo;\n\npublic class Demo {}\n")))
	if err != nil || got != "com.example.demo" {
		t.Errorf("package = %q, %v; want com.example.demo", got, err)
	}
	if pkg, parsedErr := fixture.ParsedPackage(Parse([]byte("public class Demo {}\n"))); parsedErr != nil || pkg != "" {
		t.Errorf("package default = %q, %v; want empty", pkg, parsedErr)
	}
	if _, parsedErr := fixture.ParsedPackage(Parse([]byte("package a;\npackage b;\n"))); parsedErr == nil {
		t.Fatal("Parse succeeded on duplicate package clauses")
	}
}

func TestDefinesMain(t *testing.T) {
	if !Parse([]byte("package demo;\n\npublic class Main {\n  public static void main(String[] args) {}\n}\n")).Main {
		t.Error("DefinesMain missed a main method")
	}
	if Parse([]byte("package demo;\n\npublic class Demo {\n  // public static void main(String[] args)\n}\n")).Main {
		t.Error("DefinesMain matched a commented main")
	}
	if Parse([]byte("package demo;\n\npublic class Demo {\n  public String hello() { return \"x\"; }\n}\n")).Main {
		t.Error("DefinesMain matched a library source")
	}
}

func TestIsStdLib(t *testing.T) {
	for _, imp := range []string{"java.util.List", "java.util", "javax.swing.JFrame", "javax.xml.parsers.DocumentBuilder", "jdk.internal.Foo", "org.w3c.dom.Node", "org.xml.sax.Parser"} {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
	for _, imp := range []string{"com.example.Widget", "Widget", "javax.inject.Inject", "javax.servlet.Servlet", "javax.annotation.Nullable", "javax.xml.bind.JAXBContext", "javafx.application.Application", "javaxfoo.Bar", "com.sun.jna.Native", "sun.foo.Bar"} {
		if IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = true, want false", imp)
		}
	}
}

func TestParseImportsStaticDeclaringType(t *testing.T) {
	src := "package demo;\n\nimport static com.example.Widget.create;\nimport static com.example.Widget.MAX;\nimport static com.example.Widget.*;\nimport static com.example.Outer.Inner.build;\nimport static java.lang.Math.max;\nimport static Local.go;\n// import static com.fake.Commented.x;\n/* import static com.fake.Blocked.y; */\nimport com.example.Gadget;\n"
	got := Parse([]byte(src)).Imports
	want := []string{"Local", "com.example.Gadget", "com.example.Outer.Inner", "com.example.Widget", "java.lang.Math.max"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsWildcardStaysQualified(t *testing.T) {
	got := Parse([]byte("package demo;\n\nimport com.example.*;\nimport java.util.*;\nimport static com.example.Widget.*;\n")).Imports
	want := []string{"com.example.*", "com.example.Widget", "java.util"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsTreeSitterShapes(t *testing.T) {
	tests := []struct {
		name, src string
		want      []string
	}{
		{"comment between segments", "import a./*x*/B;\n", []string{"a.B"}},
		{"multiline import", "import a.b\n    .C;\n", []string{"a.b.C"}},
		{"text block inert", "class A { String s = \"\"\"\nimport x.Y;\n\"\"\"; }\nimport k.L;\n", []string{"k.L"}},
		{"unicode identifiers", "import com.exämple.Wïdget;\n", []string{"com.exämple.Wïdget"}},
		{"truncated import", "import a.B;\nimport c.D;\nimport e.", []string{"a.B", "c.D"}},
		{"unclosed string after imports", "package p;\nimport a.B;\nimport c.D;\nclass X { String s = \"oops\n", []string{"a.B", "c.D"}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := Parse([]byte(tt.src)).Imports; !reflect.DeepEqual(got, tt.want) {
				t.Errorf("ParseImports = %v, want %v", got, tt.want)
			}
		})
	}
}

func TestDefinesMainNestedClass(t *testing.T) {
	if !Parse([]byte("class Outer {\n  static class Inner {\n    public static void main(String[] a) {}\n  }\n}\n")).Main {
		t.Error("DefinesMain missed a nested main")
	}
	if Parse([]byte("class A { private void main(String[] a) {} static int main() { return 0; } }\n")).Main {
		t.Error("DefinesMain matched a private or non-void main")
	}
}

func TestMainClass(t *testing.T) {
	const main = "public static void main(String[] a) {}"
	for _, tc := range []struct{ src, want string }{
		{"class Main { " + main + " }", "Main"},
		{"package demo; class Main { " + main + " }", "demo.Main"},
		{"package demo; class Outer { static class Inner { " + main + " } }", "demo.Outer$Inner"},
		{"package demo; class Main { static class Inner { " + main + " } " + main + " }", "demo.Main"},
		{"package demo; class Helper {} interface Main { static void main(String[] a) {} }", "demo.Main"},
		{"package demo; class Helper {}", ""},
		{"package demo; class Main { void main() {} }", "demo.Main"},
		{"class Main { protected void main(String... a) {} }", "Main"},
		{"class Main { static void main(final String a[]) {} }", "Main"},
		{"class Main { Main() {} void main() {} }", "Main"},
		{"class Main { Main(int n) {} void main() {} }", ""},
		{"class Main { private void main() {} }", ""},
		{"class Main { private static void main(String[] a) {} }", ""},
		{"class Main { void main(int n) {} }", ""},
		{"class Main { static void main(java.util.List<String[]> a) {} }", ""},
		{"class Main { int main() { return 0; } }", ""},
		{"abstract class Main { void main() {} }", ""},
		{"interface Main { void main(); }", ""},
		{"interface Main { default void main() {} }", ""},
		{"class Outer { class Inner { void main() {} } }", ""},
		{"class Outer { static class Inner { void main() {} } }", "Outer$Inner"},
	} {
		if got := Parse([]byte(tc.src)).MainClass; got != tc.want {
			t.Errorf("%s: main class = %q, want %q", tc.src, got, tc.want)
		}
	}
}

func TestCompactSourceHasNamelessMain(t *testing.T) {
	for _, src := range []string{"void main() {}", "import java.util.List;\nString name() { return \"\"; }\nvoid main(String[] args) {}", "static void main() {}\nclass Helper {}"} {
		if got := Parse([]byte(src)); !got.Main || got.MainClass != "" {
			t.Errorf("%s: main = %v in %q, want one without a class", src, got.Main, got.MainClass)
		}
	}
}

func TestParseReportsPackageMainAndImports(t *testing.T) {
	got := Parse([]byte("package demo;\n\nimport com.example.Widget;\n\npublic class Main {\n  public static void main(String[] args) {}\n}\n"))
	if got.Package != "demo" || got.PackageErr != nil || !got.Main || !reflect.DeepEqual(got.Imports, []string{"com.example.Widget"}) {
		t.Errorf("Parse = %+v", got)
	}
	if duplicate := Parse([]byte("package a;\npackage b;\n")); duplicate.PackageErr == nil || duplicate.Main {
		t.Errorf("Parse duplicate package = %+v, want a package error", duplicate)
	}
}

func TestParseFindsClassesNamedInFull(t *testing.T) {
	src := `package demo;
import a.b.Imported;
import a.b.Wild.*;
class App extends c.d.Base<e.Arg> {
  Object made = new f.g.Made();
  int n = h.i.Tool.run(this.field.Size, "j.k.Text");
  // l.m.Comment
}
`
	want := map[string]bool{"c.d.Base": true, "e.Arg": true, "f.g.Made": true, "h.i.Tool": true}
	if got := Parse([]byte(src)).Conditional; !reflect.DeepEqual(got, want) {
		t.Errorf("conditional = %v, want %v", got, want)
	}
}

func TestParseFindsPackageAnnotationsNamedInFull(t *testing.T) {
	src := "@a.b.Marker\n@c.d.Valued(e.f.Arg.class)\npackage demo.info;\n"
	want := map[string]bool{"a.b.Marker": true, "c.d.Valued": true, "e.f.Arg": true}
	if got := Parse([]byte(src)).Conditional; !reflect.DeepEqual(got, want) {
		t.Errorf("conditional = %v, want %v", got, want)
	}
}

func TestParseListsTopLevelTypes(t *testing.T) {
	src := Parse([]byte("package a;\npublic class One { class Inner {} }\nclass Two {}\ninterface Three {}\nenum Four {}\nrecord Five() {}\n@interface Six {}\n"))
	if want := []string{"One", "Two", "Three", "Four", "Five", "Six"}; !slices.Equal(src.Definitions, want) {
		t.Errorf("Definitions = %v, want %v", src.Definitions, want)
	}
}
