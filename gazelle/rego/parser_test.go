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

func TestParseRules(t *testing.T) {
	const allow = "allow if {\n\tinput.ok\n}\n"
	tests, others, both := ruleKinds{tests: true}, ruleKinds{others: true}, ruleKinds{tests: true, others: true}
	v0, v0Tests := ruleKinds{others: true, v0: true}, ruleKinds{tests: true, v0: true}
	for _, tc := range []struct {
		name, src string
		want      ruleKinds
	}{
		{"no rules", "package a\nimport rego.v1\n", ruleKinds{}},
		{"plain rule", allow, others},
		{"test", "test_ok if {\n\ttrue\n}\n", tests},
		{"test beside a rule", allow + "test_ok if allow\n", both},
		{"rule after a test", "test_ok if {\n\tx := {\"a\": [1]}\n}\n" + allow, both},
		{"indented test", "  test_ok if true\n", tests},
		{"assigned test", "test_ok := true\n", tests},
		{"default test", "default test_ok := true\n", tests},
		{"test for each case", "test_ok[note] if {\n\tsome note in [\"a\"]\n}\n", tests},
		{"nested test", "auth.test_ok if true\n", tests},
		{"quoted test", "auth[\"test_ok\"] if true\n", tests},
		{"test with else", "test_ok if {\n\tfalse\n}\nelse := true\n", tests},
		{"function", "test_ok(x) if x\n", others},
		{"skipped test", "todo_test_ok if true\n", others},
		{"other word", "testing if true\n", others},
		{"call in a body", "allow if {\n\ttest_ok\n}\n", others},
		{"body on the next line", "allow if\n\ttest_ok\n", others},
		{"brace in a string", "allow if {\n\tx := \"}\"\n\ttest_ok\n}\n", others},
		{"comment", "# test_ok if true\n" + allow, others},
		{"raw string", "allow := `\ntest_ok if true\n`\n", others},
		{"v0 rule", "allow {\n\tinput.ok\n}\n", v0},
		{"v0 one line", "allow { input.ok }\n", v0},
		{"v0 partial set", "violation[{\"msg\": msg}] {\n\tmsg := \"no\"\n}\n", v0},
		{"v0 function", "double(x) = y {\n\ty := x * 2\n}\n", v0},
		{"v0 value", "name = input.name {\n\tinput.ok\n}\n", v0},
		{"v0 test", "test_ok {\n\ttrue\n}\n", v0Tests},
		{"object value", "limits := {\n\t\"a\": 1,\n}\n", others},
		{"default object", "default limits = {}\n", others},
		{"comprehension", "names := {n | n := input.names[_]}\n", others},
		{"set union", "both := input.a | {1}\n", others},
		{"contains rule", "deny contains {\"msg\": \"no\"} if input.bad\n", others},
		{"brace in a call", "n := count({1, 2})\n", others},
	} {
		t.Run(tc.name, func(t *testing.T) {
			for _, src := range []string{tc.src, strings.ReplaceAll(tc.src, "\n", "\r\n")} {
				if got := parseRules([]byte(src)); got != tc.want {
					t.Errorf("parseRules(%q) = %+v, want %+v", src, got, tc.want)
				}
			}
		})
	}
}

func TestParseImportsNone(t *testing.T) {
	if got := ParseImports([]byte("package a\nimport rego.v1\n")); len(got) != 0 {
		t.Errorf("got %q, want none", got)
	}
}
