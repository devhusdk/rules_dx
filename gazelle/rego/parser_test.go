package rego

import (
	"slices"
	"strings"
	"testing"
)

func TestParsePackage(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{"simple", "package greet\n", "greet"},
		{"nested", "# header\npackage authz.rules.v2\n\nallow := true\n", "authz.rules.v2"},
		{"commented out", "# package old\npackage current\n", "current"},
		{"indented", "  package spaced\n", "spaced"},
		{"quoted key", "package lib[\"to-json\"].v1\n", "lib.to-json.v1"},
		{"none", "allow := true\n", ""},
	}
	for _, tc := range cases {
		if got := ParsePackage([]byte(tc.src)); got != tc.want {
			t.Errorf("%s: got %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestParseImports(t *testing.T) {
	src := `package app

import rego.v1
import future.keywords.if
import input.user
import data.authz.allow
import data.lib.strings as str
import data.lib.strings
# import data.commented.out
import data.zeta # trailing " comment
import data.lib["to-json"] as conv

x := "import data.in.string"
y := ` + "`\nimport data.in.raw # \n`" + `
import data.after.raw
`
	got := ParseImports([]byte(strings.ReplaceAll(src, "\n", "\r\n")))
	if lf := ParseImports([]byte(src)); !slices.Equal(got, lf) {
		t.Errorf("CRLF gives %q, LF gives %q", got, lf)
	}
	want := []string{"after.raw", "authz.allow", "lib.strings", "lib.to-json", "zeta"}
	if !slices.Equal(got, want) {
		t.Errorf("got %q, want %q", got, want)
	}
}

func TestParseImportsNone(t *testing.T) {
	if got := ParseImports([]byte("package a\nimport rego.v1\n")); len(got) != 0 {
		t.Errorf("got %q, want none", got)
	}
}
