package swift

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func TestParseImports(t *testing.T) {
	src := `// import Commented
/* import Block */
import Foundation
@testable import Greeter
public import Util
import struct Other.Thing
import First; import Größe
let s = "x"; import ` + "`Quoted`" + `
`
	got := Parse([]byte(src))
	want := []string{"First", "Foundation", "Greeter", "Größe", "Other", "Quoted", "Util"}
	if !reflect.DeepEqual(got.Imports, want) || got.Main {
		t.Fatalf("Parse = %+v, want imports %v and no main", got, want)
	}
}

func TestParseImportsSkipsStringsAndNestedComments(t *testing.T) {
	for _, tc := range []struct {
		name string
		src  string
	}{
		{"nested block comment", "/* outer\n/* inner */\nimport Fake\n*/\nimport Real\n"},
		{"multi-line string", "let t = \"\"\"\nimport Fake\n\"\"\"\nimport Real\n"},
		{"escaped quote in multi-line string", "let t = \"\"\"\n\\\"\"\"\nimport Fake\n\"\"\"\nimport Real\n"},
		{"raw multi-line string", "let t = #\"\"\"\n\"\"\"\nimport Fake\n\"\"\"#\nimport Real\n"},
		{"interpolated string literal", "let t = \"\"\"\n\\(f(\")\"))\nimport Fake\n\"\"\"\nimport Real\n"},
		{"comment marker in string", "let u = \"http://x /*\"\nimport Real\n"},
		{"block comment before import", "/* c */ import Real\n"},
		{"nested call in interpolation", "let t = \"\\(f(1) + \"; import Fake; \")\"\nimport Real\n"},
		{"quoted parenthesis in interpolation", "let t = \"\\(f(\")\") + \"; import Fake; \")\"\nimport Real\n"},
		{"unterminated block comment", "import Real\n/* open\nimport Fake\n"},
		{"unterminated multi-line string", "import Real\nlet t = \"\"\"\nimport Fake\n"},
		{"unterminated string stops at line end", "let u = \"open\nimport Real\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := Parse([]byte(tc.src)).Imports; !reflect.DeepEqual(got, []string{"Real"}) {
				t.Fatalf("Parse(%q).Imports = %v, want [Real]", tc.src, got)
			}
		})
	}
}

func TestDefinesMain(t *testing.T) {
	for _, tc := range []struct {
		src  string
		want bool
	}{
		{"@main\nstruct App {}\n", true},
		{"/* a */\n@main\nstruct App {}\n", true},
		{"@MainActor @main\nstruct App {}\n", true},
		{"@available(macOS 13, *) @main struct App {}\n", true},
		{"@MainActor\nstruct App {}\n", false},
		{"import App; @main struct Tool {}\n", true},
		{"@mainly struct App {}\n", false},
		{"// @main\nstruct App {}\n", false},
		{"/* /* */\n@main\n*/\nstruct App {}\n", false},
		{"let doc = \"\"\"\n@main\n\"\"\"\n", false},
	} {
		if got := Parse([]byte(tc.src)).Main; got != tc.want {
			t.Errorf("Parse(%q).Main = %v, want %v", tc.src, got, tc.want)
		}
	}
}

func TestParseCacheParsesEachContentOnce(t *testing.T) {
	content := []byte("import Foundation\n")
	c := parseCache{}
	if got := c.get(content); !reflect.DeepEqual(got.Imports, []string{"Foundation"}) {
		t.Fatalf("get = %+v", got)
	}
	c[string(content)] = common.ParsedSource{Imports: []string{"Cached"}}
	if got := c.get([]byte("import Foundation\n")); !reflect.DeepEqual(got.Imports, []string{"Cached"}) {
		t.Fatalf("get parsed the same content again: %+v", got)
	}
}

func TestIsStdLib(t *testing.T) {
	if !IsStdLib("Foundation") || !IsStdLib("XCTest") || IsStdLib("Greeter") {
		t.Error("IsStdLib classifies wrongly")
	}
}
