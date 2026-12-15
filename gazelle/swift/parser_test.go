package swift

import (
	"reflect"
	"testing"
)

func TestParseImports(t *testing.T) {
	src := `// import Commented
/* import Block */
import Foundation
@testable import Greeter
public import Util
import struct Other.Thing
let s = "x"
`
	got := ParseImports([]byte(src))
	want := []string{"Foundation", "Greeter", "Other", "Util"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("ParseImports = %v, want %v", got, want)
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
		{"unterminated string stops at line end", "let u = \"open\nimport Real\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := ParseImports([]byte(tc.src)); !reflect.DeepEqual(got, []string{"Real"}) {
				t.Fatalf("ParseImports(%q) = %v, want [Real]", tc.src, got)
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
		{"@mainly struct App {}\n", false},
		{"// @main\nstruct App {}\n", false},
		{"/* /* */\n@main\n*/\nstruct App {}\n", false},
		{"let doc = \"\"\"\n@main\n\"\"\"\n", false},
	} {
		if got := DefinesMain([]byte(tc.src)); got != tc.want {
			t.Errorf("DefinesMain(%q) = %v, want %v", tc.src, got, tc.want)
		}
	}
}

func TestIsStdLib(t *testing.T) {
	if !IsStdLib("Foundation") || !IsStdLib("XCTest") || IsStdLib("Greeter") {
		t.Error("IsStdLib classifies wrongly")
	}
}
