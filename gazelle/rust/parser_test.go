package rust

import (
	"errors"
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
)

func mustParse(t *testing.T, path, src string) *FileFacts {
	t.Helper()
	facts, err := ParseFacts(path, []byte(src))
	if err != nil {
		t.Fatalf("ParseFacts(%s) unexpected error: %v", path, err)
	}
	return facts
}

func usePaths(facts *FileFacts) []string {
	out := make([]string, 0, len(facts.Uses))
	for _, u := range facts.Uses {
		out = append(out, u.Path)
	}
	return out
}

func TestParseBasicLib(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
pub mod parser;
mod layout;
use std::collections::HashMap;
use crate::naming::Normalize;
extern crate serde;
`)
	if len(facts.Modules) != 2 {
		t.Fatalf("modules = %+v", facts.Modules)
	}
	if facts.Modules[0].Name != "parser" || facts.Modules[1].Name != "layout" {
		t.Errorf("modules = %+v", facts.Modules)
	}
	for _, m := range facts.Modules {
		if m.Inline || m.CfgTest {
			t.Errorf("module %+v should be a plain file module", m)
		}
	}
	got := usePaths(facts)
	want := []string{"std::collections::HashMap", "crate::naming::Normalize"}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("uses = %v, want %v", got, want)
	}
	if len(facts.Externs) != 1 || facts.Externs[0].Name != "serde" {
		t.Errorf("externs = %+v", facts.Externs)
	}
	if facts.HasTests || facts.HasExpansion {
		t.Error("plain lib must not report test markers")
	}
}

func TestParseInertRegions(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
pub mod real;
const S: &str = "#[test] fn fake() {}";
const C: char = '\'';
fn live<'a>(x: &'a str) -> &'a str { x }
macro_rules! gen {
    () => {
        #[test]
        fn generated() {}
        use hidden::dep;
        mod hidden;
    };
}
`)
	if len(facts.Modules) != 1 || facts.Modules[0].Name != "real" {
		t.Errorf("modules = %+v, want only [real]", facts.Modules)
	}
	if len(facts.Uses) != 0 {
		t.Errorf("uses = %+v, macro body must be inert", facts.Uses)
	}
	if facts.HasTests {
		t.Error("comment/string/macro #[test] must not trigger a unit-test target")
	}
}

func TestParseUseGroupsAndAliases(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
use std::{collections::HashMap, fmt::{self, Display}};
use serde::Serialize as Serial;
use crate::inner::*;
use super::sibling::Item;
`)
	got := usePaths(facts)
	want := []string{
		"std::collections::HashMap",
		"std::fmt",
		"std::fmt::Display",
		"serde::Serialize",
		"crate::inner::*",
		"super::sibling::Item",
	}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("uses = %v, want %v", got, want)
	}
	if !facts.Uses[4].Glob {
		t.Errorf("crate::inner::* must be marked as a glob: %+v", facts.Uses[4])
	}
}

func TestParseExternCrateAlias(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
extern crate serde_json as json;
extern "C" {
    fn opaque() -> u32;
}
`)
	if len(facts.Externs) != 1 {
		t.Fatalf("externs = %+v", facts.Externs)
	}
	if facts.Externs[0].Name != "serde_json" || facts.Externs[0].As != "json" {
		t.Errorf("externs = %+v", facts.Externs)
	}
}

func TestParsePathAttr(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
#[path = "custom/location.rs"]
pub mod renamed;
#[path = "../shared.rs"]
mod shared;
`)
	if len(facts.Modules) != 2 {
		t.Fatalf("modules = %+v", facts.Modules)
	}
	if facts.Modules[0].Path != "custom/location.rs" {
		t.Errorf("modules[0] = %+v", facts.Modules[0])
	}
	if facts.Modules[1].Path != "../shared.rs" {
		t.Errorf("modules[1] = %+v", facts.Modules[1])
	}
}

func TestParseTestRegions(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
pub mod live;
#[cfg(test)]
mod tests;
use std::fmt::Debug;
#[cfg(test)]
use test_only::Helper;
#[test]
fn passes() {}
fn other() {}
`)
	if !facts.HasTests {
		t.Error("expected HasTests from #[test] fn")
	}
	testMods := 0
	for _, m := range facts.Modules {
		if m.CfgTest {
			testMods++
			if m.Name != "tests" {
				t.Errorf("unexpected test module %+v", m)
			}
		}
	}
	if testMods != 1 {
		t.Errorf("modules = %+v, want exactly one test module", facts.Modules)
	}
	testUses := 0
	for _, u := range facts.Uses {
		if u.CfgTest {
			testUses++
			if u.Path != "test_only::Helper" {
				t.Errorf("unexpected test use %+v", u)
			}
		}
	}
	if testUses != 1 {
		t.Errorf("uses = %+v, want exactly one test-only use", facts.Uses)
	}
}

func TestParseInlineModPropagatesTestScope(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
pub mod live;
#[cfg(test)]
mod inner {
    use scoped::Only;
    #[test]
    fn it_works() {}
}
`)
	if !facts.HasTests {
		t.Errorf("expected test markers, got %+v", facts)
	}
	for _, u := range facts.Uses {
		if !u.CfgTest {
			t.Errorf("use inside #[cfg(test)] inline mod must be test-only: %+v", u)
		}
	}
}

func TestParseInlineModParent(t *testing.T) {
	cases := []struct {
		src, name, parent string
		fromFileDir       bool
	}{
		{"mod a { mod b { mod c; } }\n", "c", "a/b", false},
		{"mod top;\n", "top", "", false},
		{"#[path = \"d\"] mod x { mod y; }\n", "y", "d", true},
		{"mod o { #[path = \"d\"] mod x { mod y; } }\n", "y", "o/d", false},
		{"mod o { #[path = \"/abs\"] mod x { mod y; } }\n", "y", "/abs", false},
	}
	for _, c := range cases {
		facts := mustParse(t, "src/lib.rs", c.src)
		var got *ModuleDecl
		for i := range facts.Modules {
			if facts.Modules[i].Name == c.name {
				got = &facts.Modules[i]
			}
		}
		if got == nil {
			t.Errorf("src %q: no module %s in %+v", c.src, c.name, facts.Modules)
			continue
		}
		if got.Parent != c.parent || got.ParentFromFileDir != c.fromFileDir {
			t.Errorf("src %q: %s = %+v, want Parent %q ParentFromFileDir %v", c.src, c.name, *got, c.parent, c.fromFileDir)
		}
	}
}

func TestParseModScope(t *testing.T) {
	type modWant struct {
		name, scope, parent string
	}
	type useWant struct {
		path, scope string
		cfgTest     bool
	}
	cases := []struct {
		src  string
		mods []modWant
		uses []useWant
	}{
		{
			src:  "mod a { mod b { mod c; use x::Y; } }\nuse top::Z;\n",
			mods: []modWant{{"a", "", ""}, {"b", "a", "a"}, {"c", "a/b", "a/b"}},
			uses: []useWant{{"x::Y", "a/b", false}, {"top::Z", "", false}},
		},
		{
			src:  "#[path = \"d\"] mod x { mod y; use y::T; }\n",
			mods: []modWant{{"x", "", ""}, {"y", "x", "d"}},
			uses: []useWant{{"y::T", "x", false}},
		},
		{
			src:  "#[cfg(test)] mod tests { use tempfile::tempdir; }\n",
			mods: []modWant{{"tests", "", ""}},
			uses: []useWant{{"tempfile::tempdir", "tests", true}},
		},
		{
			src:  "#[cfg(test)] mod tests { mod helpers; struct F { x: u8 } impl F { } use helpers::Y; }\nuse after::Z;\n",
			mods: []modWant{{"tests", "", ""}, {"helpers", "tests", "tests"}},
			uses: []useWant{{"helpers::Y", "tests", true}, {"after::Z", "", false}},
		},
		{
			src:  "mod a { struct S { x: u8 } mod b; }\nmod c;\n",
			mods: []modWant{{"a", "", ""}, {"b", "a", "a"}, {"c", "", ""}},
		},
	}
	for _, c := range cases {
		facts := mustParse(t, "src/lib.rs", c.src)
		var mods []modWant
		for _, m := range facts.Modules {
			mods = append(mods, modWant{m.Name, m.Scope, m.Parent})
		}
		var uses []useWant
		for _, u := range facts.Uses {
			uses = append(uses, useWant{u.Path, u.Scope, u.CfgTest})
		}
		if !sameElements(mods, c.mods) {
			t.Errorf("src %q: modules = %+v, want %+v", c.src, mods, c.mods)
		}
		if !sameElements(uses, c.uses) {
			t.Errorf("src %q: uses = %+v, want %+v", c.src, uses, c.uses)
		}
	}
}

func sameElements[T comparable](got, want []T) bool {
	if len(got) != len(want) {
		return false
	}
	seen := make(map[T]int, len(want))
	for _, w := range want {
		seen[w]++
	}
	for _, g := range got {
		if seen[g] == 0 {
			return false
		}
		seen[g]--
	}
	return true
}

func TestParseInnerCfgTest(t *testing.T) {
	facts := mustParse(t, "src/tests.rs", "#![cfg(test)]\nuse helper::Util;\n")
	if !facts.InnerCfgTest {
		t.Error("expected InnerCfgTest for #![cfg(test)]")
	}
}

func TestParseCfgPredicateDecidesTestOnly(t *testing.T) {
	for predicate, testOnly := range map[string]bool{
		`test`:                               true,
		`test,`:                              true,
		`all(test, not(unix))`:               true,
		`all(unix, test)`:                    true,
		`all(unix, any(test, all(test)))`:    true,
		`not(not(test))`:                     true,
		`not(any(unix, not(test)))`:          true,
		`all(test, feature = "),(")`:         true,
		`any(test, feature = "x")`:           false,
		`any(target_os = "linux", test)`:     false,
		`any(unix, all(test, windows))`:      false,
		`all(any(test, unix), unix)`:         false,
		`not(test)`:                          false,
		`all(unix, not(test))`:               false,
		`not(all(test, unix))`:               false,
		`any()`:                              false,
		`all()`:                              false,
		`feature = "test"`:                   false,
		`all(test, not(test))`:               false,
		`any(/* test */ unix, /* c */ test)`: false,
	} {
		facts := mustParse(t, "src/lib.rs", "#[cfg("+predicate+")]\nuse dep::Thing;\n#[cfg("+predicate+")]\nmod m;\n#[cfg("+predicate+")]\nfn f() { other::g(); }\n")
		if len(facts.Uses) != 1 || facts.Uses[0].CfgTest != testOnly {
			t.Errorf("cfg(%s): uses = %+v, want test-only %v", predicate, facts.Uses, testOnly)
		}
		if len(facts.Modules) != 1 || facts.Modules[0].CfgTest != testOnly {
			t.Errorf("cfg(%s): modules = %+v, want test-only %v", predicate, facts.Modules, testOnly)
		}
		if len(facts.PathRefs) != 1 || facts.PathRefs[0].CfgTest != testOnly {
			t.Errorf("cfg(%s): path refs = %+v, want test-only %v", predicate, facts.PathRefs, testOnly)
		}
	}
}

func TestParseAmbiguousAttributeFails(t *testing.T) {
	for _, tc := range []struct {
		src       string
		line, col int
		attr      string
	}{
		{"#[cfg_attr(test, path = \"fake.rs\")]\nmod maybe;\n", 1, 1, "#[cfg_attr(test, path = \"fake.rs\")]"},
		{"#[cfg_attr(test, allow(unused))]\nuse maybe::Thing;\n", 1, 1, "#[cfg_attr(test, allow(unused))]"},
		{"#[cfg_attr(test, ignore)]\nfn flaky() {}\n", 1, 1, "#[cfg_attr(test, ignore)]"},
		{"// c\nconst S: &str = \"a\nb\";\nfn a() {}\n\n#[cfg_attr(any(target_os = \"linux\", test), inline)]\nfn b() {}\n", 6, 1, "#[cfg_attr(any(target_os = \"linux\", test), inline)]"},
		{"mod x {\n    #[test]\n    #[cfg_attr(test, ignore)]\n    fn b() {}\n}\n", 3, 5, "#[cfg_attr(test, ignore)]"},
		{"const S: &str = \"é\"; #[cfg_attr(test, ignore)] fn b() {}\n", 1, 23, "#[cfg_attr(test, ignore)]"},
	} {
		_, err := ParseFacts("src/lib.rs", []byte(tc.src))
		var amb *AmbiguousError
		if !errors.As(err, &amb) {
			t.Errorf("src %q: expected ambiguous-context error, got %v", tc.src, err)
			continue
		}
		if amb.Path != "src/lib.rs" || amb.Line != tc.line || amb.Col != tc.col {
			t.Errorf("src %q: got %s:%d:%d want %d:%d", tc.src, amb.Path, amb.Line, amb.Col, tc.line, tc.col)
		}
		if got := tc.src[amb.StartByte:amb.EndByte]; got != tc.attr {
			t.Errorf("src %q: span %q want %q", tc.src, got, tc.attr)
		}
		want := fmt.Sprintf("src/lib.rs:%d:%d: ambiguous test context", tc.line, tc.col)
		if !strings.Contains(err.Error(), want) {
			t.Errorf("src %q: message %v lacks %q", tc.src, err, want)
		}
	}
}

func TestParseNonTestCfgIsUnconditional(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
#[cfg(feature = "fast")]
use accel::Turbo;
#[cfg(unix)]
mod platform;
`)
	if len(facts.Uses) != 1 || facts.Uses[0].CfgTest {
		t.Errorf("uses = %+v, feature-gated use must be a production edge", facts.Uses)
	}
	if len(facts.Modules) != 1 || facts.Modules[0].CfgTest {
		t.Errorf("modules = %+v, cfg-gated mod must be a production module", facts.Modules)
	}
}

func TestParseRawStringsInert(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
const RAW: &str = r#"use fake::Dep; mod fake;"#;
const BYTES: &[u8] = b"use nope::X;";
pub mod real;
`)
	if len(facts.Modules) != 1 || facts.Modules[0].Name != "real" {
		t.Errorf("modules = %+v", facts.Modules)
	}
	if len(facts.Uses) != 0 {
		t.Errorf("uses = %+v, raw strings must be inert", facts.Uses)
	}
}

func TestParsePubRestrictedMod(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
pub(crate) mod internal;
pub(in crate::parent) mod scoped;
`)
	if len(facts.Modules) != 2 {
		t.Fatalf("modules = %+v", facts.Modules)
	}
	if facts.Modules[0].Name != "internal" || facts.Modules[1].Name != "scoped" {
		t.Errorf("modules = %+v", facts.Modules)
	}
}

func TestParseMalformedItems(t *testing.T) {
	cases := []string{
		"mod;",
		"mod name",
		"mod name = bad;",
		"use thing",
		"use ;",
		"extern crate ;",
		"extern crate name as ;",
	}
	for _, source := range cases {
		if _, err := ParseFacts("broken.rs", []byte(source)); err == nil {
			t.Errorf("expected parse failure for %q", source)
		}
	}
}

func TestExternAliasImportsCrateName(t *testing.T) {
	tree := map[string]*FileFacts{"src/lib.rs": mustParse(t, "src/lib.rs", "extern crate serde_json as json;\nuse json::Value;\n")}
	got := importsForEdition(tree, "2021", "src/lib.rs")
	if len(got.production) != 1 || got.production[0] != "serde_json" {
		t.Errorf("production = %v, want [serde_json]", got.production)
	}
}

func TestTestFeatureGivesTheTestCrate(t *testing.T) {
	const uses = "extern crate test as libtest;\nuse test::Bencher;\n"
	for source, want := range map[string]string{
		"#![feature(test)]\n" + uses:               "",
		"#![feature(never_type, test)]\n" + uses:   "",
		"#![feature(never_type)]\n" + uses:         "test",
		"mod inner { #![feature(test)] }\n" + uses: "test",
	} {
		got := importsForEdition(map[string]*FileFacts{"src/lib.rs": mustParse(t, "src/lib.rs", source)}, "2021", "src/lib.rs")
		if production := strings.Join(got.production, ","); production != want {
			t.Errorf("%q: production = %q, want %q", source, production, want)
		}
	}
}

func TestParseTestAttributesOnAllItems(t *testing.T) {
	facts := mustParse(t, "tests.rs", `
#[cfg(test)] use test_use::Thing;
#[cfg(test)] extern crate test_extern;
#[cfg(test)] mod file_tests;
mod inline {
    #[test]
    fn nested() {}
}
`)
	if !facts.HasTests || !facts.Uses[0].CfgTest || !facts.Externs[0].CfgTest || !facts.Modules[0].CfgTest {
		t.Errorf("test attributes = %+v", facts)
	}
}

func TestParseAmbiguousAttributesOnAllItems(t *testing.T) {
	for _, source := range []string{
		"#[cfg_attr(test, allow(unused))] use maybe::Thing;",
		"#[cfg_attr(test, allow(unused))] extern crate maybe;",
		"mod inline { #[cfg_attr(test, allow(unused))] use maybe::Thing; }",
		"fn f() { #[cfg_attr(test, allow(unused))] use m::T; }",
	} {
		if _, err := ParseFacts("ambiguous.rs", []byte(source)); err == nil {
			t.Errorf("ambiguous item accepted: %s", source)
		}
	}
}

func TestParseFunctionAndExternEdges(t *testing.T) {
	facts := mustParse(t, "edge.rs", "extern crate plain;\nfn declaration();\nfn unclosed() {\n")
	if len(facts.Externs) != 1 || facts.Externs[0].Name != "plain" {
		t.Errorf("externs = %+v", facts.Externs)
	}
	if _, err := ParseFacts("edge.rs", []byte("extern crate plain next;\n")); err == nil {
		t.Error("malformed extern crate accepted")
	}
}

func TestParseUnclosedItemBodyAtEOF(t *testing.T) {
	for _, source := range []string{
		"use real::Dep;\npub fn unclosed() {\n",
		"use real::Dep;\n#[test]\nasync fn t() -> u8 {\n    let x = 1;\n",
		"use real::Dep;\nfn unclosed() {\n    if x {\n",
		"use real::Dep;\nfn a() {}\nimpl S {\n    fn m() {\n",
	} {
		facts, err := ParseFacts("partial.rs", []byte(source))
		if err != nil {
			t.Errorf("%q: %v", source, err)
			continue
		}
		if got := strings.Join(usePaths(facts), ","); got != "real::Dep" {
			t.Errorf("%q: uses = %s, want real::Dep", source, got)
		}
	}
	facts := mustParse(t, "partial.rs", "#![cfg(test)]\nmod m;\nfn t() {\n    if x {\n")
	if !facts.InnerCfgTest || len(facts.Modules) != 1 || facts.Modules[0].Name != "m" {
		t.Errorf("facts = %+v", facts)
	}
	for _, source := range []string{
		"fn unclosed() {\n    use lost::Dep;\n",
		"fn unclosed() {\n    if x {\n        use lost::Dep;\n",
		"fn unclosed() {\n    mod lost\n",
		"fn unclosed(\n",
		"fn unclosed() {\n}\n}\n",
		"mod m {\n",
		"mod m {\n    fn f() {\n",
		"stray fn unclosed() {\n",
	} {
		if _, err := ParseFacts("partial.rs", []byte(source)); err == nil {
			t.Errorf("%q accepted", source)
		}
	}
}

func TestParseFnBodyUses(t *testing.T) {
	type use struct {
		path  string
		test  bool
		scope string
	}
	cases := []struct {
		name string
		src  string
		want []use
	}{
		{"plain", "fn f() { use serde_json::Value; }", []use{{"serde_json::Value", false, ""}}},
		{"test attr", "#[test] fn t() { use tempfile::tempdir; }", []use{{"tempfile::tempdir", true, ""}}},
		{"cfg test", "#[cfg(test)] fn h() { use x::Y; }", []use{{"x::Y", true, ""}}},
		{"nested fn", "#[test] fn t() { fn inner() { use a::B; } }", []use{{"a::B", true, ""}}},
		{"mod in fn", "fn f() { mod m { use d::E; } }", []use{{"d::E", false, "m"}}},
		{"impl method", "impl S { fn m(&self) { use e::F; } }", []use{{"e::F", false, ""}}},
		{"fn pointer cast", "#[test] fn t() { let g = if c { a as fn() } else { b as fn() }; }\nuse prod::X;", []use{{"prod::X", false, ""}}},
		{"fn pointer field", "struct S { cb: fn(u8) }\nuse foo::Bar;", []use{{"foo::Bar", false, ""}}},
		{"array sig", "#[test] fn t(x: [u8; 4]) { use z::Y; }", []use{{"z::Y", true, ""}}},
		{"macro group", "fn e() { quote! { use serde::Serialize; } let a = b != c; }", nil},
	}
	for _, c := range cases {
		facts := mustParse(t, "body.rs", c.src)
		if len(facts.Uses) != len(c.want) {
			t.Errorf("%s: uses = %+v", c.name, facts.Uses)
			continue
		}
		for i, w := range c.want {
			u := facts.Uses[i]
			if u.Path != w.path || u.CfgTest != w.test || u.Scope != w.scope {
				t.Errorf("%s: use %d = %+v, want %+v", c.name, i, u, w)
			}
		}
	}
	if facts := mustParse(t, "inner.rs", "fn f() { #![cfg(test)] }"); facts.InnerCfgTest {
		t.Errorf("inner cfg(test) in fn body set InnerCfgTest")
	}
	if facts := mustParse(t, "t.rs", "#[test] fn t() { }"); !facts.HasTests {
		t.Errorf("HasTests unset")
	}
}

func TestParseBrIdentifiersAndLeadingColons(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", "mod bridge;\nconst X: &[u8] = br\"x\"; use brotli::X;\nuse ::serde::Value;\nextern crate serde_json as json;\n")
	if len(facts.Modules) != 1 || facts.Modules[0].Name != "bridge" {
		t.Errorf("modules = %+v, want bridge", facts.Modules)
	}
	roots := map[string]bool{}
	for _, u := range facts.Uses {
		roots[useRoot(u.Path)] = true
	}
	if !roots["brotli"] || !roots["serde"] || len(roots) != 2 {
		t.Errorf("use roots = %v, want brotli and serde", roots)
	}
	if len(facts.Externs) != 1 || facts.Externs[0].Name != "serde_json" {
		t.Errorf("externs = %+v, want serde_json", facts.Externs)
	}
}

func TestParseLeadingColonsInTokenTrees(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", "#[derive(::serde::Serialize)]\nstruct S;\nfn f() { assert!(::serde_json::json!(1) == <u8 as ::std::str::FromStr>::from_str(a)); log!(<T>::inner::x, Vec::<u8>::new, self::local::y); }\n")
	roots := map[string]bool{}
	for _, u := range facts.PathRefs {
		roots[useRoot(u.Path)] = true
	}
	for _, want := range []string{"serde", "serde_json"} {
		if !roots[want] {
			t.Errorf("path refs = %v, want %s", roots, want)
		}
	}
	for _, segment := range []string{"Serialize", "str", "json", "inner", "new", "y"} {
		if roots[segment] {
			t.Errorf("path refs = %v, middle segment %s taken as a root", roots, segment)
		}
	}
}

func TestParserLiteralEdges(t *testing.T) {
	if _, err := ParseFacts("a.rs", []byte("const A: &str = \"unterminated")); err == nil {
		t.Error("unterminated string accepted")
	}
	for _, source := range []string{
		"const A: &str = r###\"use raw::X;\"###;",
		"const A: char = '\\'';",
		"const A: char = '\\u{41}';",
		"const A: u8 = b'x';",
		"const A: &[u8] = br\"use bytes::X;\";",
		"const A: &str = \"a\\\\\"; use real::X;",
		"const A: char = 'é';",
		"fn f<'a>(x: &'a str) -> &'a str { x }",
	} {
		facts := mustParse(t, "lit.rs", source)
		for _, u := range facts.Uses {
			if u.Path != "real::X" {
				t.Errorf("source %q: literal leaked use %q", source, u.Path)
			}
		}
	}
}

func TestParseAttributesAndUseEdges(t *testing.T) {
	facts := mustParse(t, "edge.rs", `
#![cfg(test)]
#[other]
pub(crate) mod inline { use foo::{self, nested::{Item}}; }
extern "C" { fn foreign(); }
fn declaration();
`)
	if !facts.InnerCfgTest || len(facts.Modules) != 1 || len(facts.Uses) != 2 {
		t.Errorf("facts = %+v", facts)
	}
	facts = mustParse(t, "edge.rs", "#[other(a = 1, pathname = 2)]\nmod m;\n#[path]\nmod n;\n#[path = bare]\nmod o;\n#[pathology = \"x\"]\nmod p;\n")
	for _, m := range facts.Modules {
		if m.Path != "" {
			t.Errorf("module %+v must not carry a path override", m)
		}
	}
	for _, source := range []string{"#[cfg(feature = \"test\")] mod a;", "#[cfg(unix)] mod a;", "#[derive(Debug)] struct S;"} {
		if attrFacts := mustParse(t, "attr.rs", source); attrFacts.Modules != nil && attrFacts.Modules[0].CfgTest {
			t.Errorf("source %q marked cfg(test)", source)
		}
	}
	if attrFacts := mustParse(t, "attr.rs", "#[ cfg ( test ) ] mod a;"); !attrFacts.Modules[0].CfgTest {
		t.Error("spaced cfg(test) not recognized")
	}
}

func TestParseTestMacroMarksTest(t *testing.T) {
	const body = "async fn t() { dev::f(); }\n"
	for _, tc := range []struct{ name, src, refs string }{
		{"top level", "#[tokio::test]\n" + body, "tokio:false dev:true"},
		{"arguments", "#[tokio::test(flavor = \"multi_thread\")]\n" + body, "tokio:false dev:true"},
		{"leading colons", "#[::tokio::test]\n" + body, "tokio:false dev:true"},
		{"gated", "#[cfg(test)]\n#[tokio::test]\n" + body, "tokio:true dev:true"},
		{"test module", "#[cfg(test)]\nmod tests {\n#[tokio::test]\n" + body + "}\n", "tokio:true dev:true"},
	} {
		facts, err := ParseFacts("src/lib.rs", []byte(tc.src))
		if err != nil {
			t.Errorf("%s: %v", tc.name, err)
			continue
		}
		var refs []string
		for _, ref := range facts.PathRefs {
			refs = append(refs, fmt.Sprintf("%s:%v", ref.Path, ref.CfgTest))
		}
		if got := strings.Join(refs, " "); got != tc.refs || !facts.HasTests {
			t.Errorf("%s: refs = %q, test = %v, want %q and a test", tc.name, got, facts.HasTests, tc.refs)
		}
	}
}

func TestParseTestScopeSettlesAmbiguity(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", "#[cfg(test)]\nmod tests {\n#[cfg(any(test, unix))]\nuse helper::Thing;\n#[cfg_attr(test, ignore)]\nfn f() {}\n}\n")
	if len(facts.Uses) != 1 || !facts.Uses[0].CfgTest {
		t.Errorf("uses = %+v, want one test-only use", facts.Uses)
	}
}

func TestParserScannerEdges(t *testing.T) {
	for _, source := range []string{"# nope", "#[unterminated", "#!", "42"} {
		if _, err := ParseFacts("scan.rs", []byte(source)); err == nil {
			t.Errorf("invalid source accepted: %q", source)
		}
	}
	if facts := mustParse(t, "scan.rs", "#![ cfg ( test ) ]\n"); !facts.InnerCfgTest {
		t.Error("spaced inner attribute not recognized")
	}
	if facts := mustParse(t, "scan.rs", "pub(crate) fn f() {}\nuse a::B;\n"); len(facts.Uses) != 1 {
		t.Errorf("uses = %+v", facts.Uses)
	}
}

func TestUseAndAttributeNestedEdges(t *testing.T) {
	facts := mustParse(t, "nested.rs", "use {foo, bar};\nuse foo::{bar::{baz, qux as q}, self as me, *};\n#[nested[a]]\nmod m;\n")
	want := "foo,bar,foo::bar::baz,foo::bar::qux,foo,foo::*"
	if got := strings.Join(usePaths(facts), ","); got != want {
		t.Errorf("uses = %s, want %s", got, want)
	}
	for _, source := range []string{"use foo::{bar;", "use foo::{;", "use ;"} {
		if _, err := ParseFacts("nested.rs", []byte(source)); err == nil {
			t.Errorf("malformed use accepted: %q", source)
		}
	}
}

func TestParserCoverageClosure(t *testing.T) {
	facts := mustParse(t, "closure.rs", "#[foo([bar])]\nmod m;\n")
	if len(facts.Modules) != 1 || facts.Modules[0].Name != "m" {
		t.Errorf("modules = %+v", facts.Modules)
	}
	if _, err := ParseFacts("closure.rs", []byte("# lone\nmod m;\n")); err == nil {
		t.Error("lone hash accepted")
	}
	if _, err := ParseFacts("closure.rs", []byte("extern C foo;\n")); err == nil {
		t.Error("malformed extern accepted")
	}
	if _, err := ParseFacts("closure.rs", []byte("#[doc = \"a\\\\b\"] #[cfg_attr(test, path = \"n.rs\")] mod m;")); err == nil {
		t.Error("escaped string hid the test token")
	}
}

func TestPrivateScannerBranches(t *testing.T) {
	facts := mustParse(t, "branch.rs", "#[path = \"a\\\\b.rs\"]\nmod x;\n#[path = \"q\\\"uote\"]\nmod y;\n")
	if len(facts.Modules) != 2 || facts.Modules[0].Path != `a\b.rs` || facts.Modules[1].Path != `q"uote` {
		t.Errorf("escaped paths = %+v", facts.Modules)
	}
	facts = mustParse(t, "branch.rs", "#[cfg(test)] extern crate name;\n#[cfg(test)] use body;\n")
	if !facts.Externs[0].CfgTest || !facts.Uses[0].CfgTest {
		t.Errorf("direct test items = %+v", facts)
	}
}

func TestParseTopLevelMacroItems(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", "cfg_if! { use x; mod shown; }\nuse real::Dep;\nfn f() { cfg_if! { use hidden; } }\nmacro_rules! m { () => { use hidden2; } }\n")
	if len(facts.Modules) != 1 || len(facts.Uses) != 2 || facts.Uses[0].Path != "x" || facts.Uses[1].Path != "real::Dep" {
		t.Errorf("facts = %+v", facts)
	}
}

func TestParseNestedMacroItemsKeepFilePositions(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", "wrap! { odd + syntax { mod inner; use dep::X; } }\nuse real::Dep;\n")
	if len(facts.Modules) != 1 || facts.Modules[0].Name != "inner" || strings.Join(usePaths(facts), ",") != "dep::X,real::Dep" {
		t.Errorf("facts = %+v", facts)
	}
	src := "// lead\nwrap! {\n  odd + syntax {\n    #[cfg_attr(test, path = \"n.rs\")]\n    mod m;\n  }\n}\n"
	_, err := ParseFacts("src/lib.rs", []byte(src))
	var amb *AmbiguousError
	if !errors.As(err, &amb) {
		t.Fatalf("expected ambiguous-context error, got %v", err)
	}
	if amb.Line != 4 || amb.Col != 5 || src[amb.StartByte:amb.EndByte] != "#[cfg_attr(test, path = \"n.rs\")]" {
		t.Errorf("got %d:%d span %q", amb.Line, amb.Col, src[amb.StartByte:amb.EndByte])
	}
}

func TestParseCfgIfBranches(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", "cfg_if::cfg_if! { if #[cfg(unix)] { mod unix; pub use libc::*; } else { mod windows; } }\n")
	if len(facts.Modules) != 2 || facts.Modules[0].Name != "unix" || facts.Modules[1].Name != "windows" || len(facts.Uses) != 1 || facts.Uses[0].Path != "libc::*" {
		t.Errorf("facts = %+v", facts)
	}
}

func TestParseUnsafeExternSafeItems(t *testing.T) {
	facts := mustParse(t, "a.rs", "unsafe extern \"C\" { pub safe fn abs(x: i32) -> i32; pub safe static X: i32; }\nmod m;\nuse a::B;\n")
	if len(facts.Modules) != 1 || len(facts.Uses) != 1 {
		t.Errorf("facts = %+v", facts)
	}
}

func TestParseLexicalForms(t *testing.T) {
	cases := []struct {
		name, src string
		uses      []string
	}{
		{"shebang", "#!/usr/bin/env run\nuse a::B;\n", []string{"a::B"}},
		{"raw identifier", "use r#type::Thing;\nmod r#mod;\n", []string{"r#type::Thing"}},
		{"nested block comment", "/* outer /* use hidden::X; */ use hidden::Y; */\nuse real::Z;\n", []string{"real::Z"}},
		{"line comment", "// use hidden::X;\nuse real::Z; // trailing\n", []string{"real::Z"}},
		{"doc comment", "/// use hidden::X;\nfn f() {}\nuse real::Z;\n", []string{"real::Z"}},
		{"closure", "fn f() { let c = || { use inner::A; }; }\n", []string{"inner::A"}},
		{"if", "fn f() { if c { use inner::B; } else { use inner::C; } }\n", []string{"inner::B", "inner::C"}},
		{"comment inside path", "use a /* c */ :: b;\n", []string{"a::b"}},
		{"spaced path", "use a :: b ::\n c;\n", []string{"a::b::c"}},
	}
	for _, c := range cases {
		facts := mustParse(t, "lex.rs", c.src)
		if got := strings.Join(usePaths(facts), ","); got != strings.Join(c.uses, ",") {
			t.Errorf("%s: uses = %s, want %s", c.name, got, strings.Join(c.uses, ","))
		}
	}
}

func TestParseSyntaxErrorPositions(t *testing.T) {
	cases := []struct {
		src       string
		line, col int
		contains  string
	}{
		{"mod;", 1, 1, "expected module name after `mod`"},
		{"use missing", 1, 12, "unterminated"},
		{"const S: &str = \"é\"; mod ;", 1, 23, "expected module name"},
		{"fn a() {}\n\nstruct = ;\n", 3, 1, "syntax error"},
	}
	for _, c := range cases {
		_, err := ParseFacts("src/lib.rs", []byte(c.src))
		if err == nil {
			t.Errorf("src %q: expected error", c.src)
			continue
		}
		prefix := fmt.Sprintf("rust: src/lib.rs:%d:", c.line)
		if !strings.HasPrefix(err.Error(), prefix) || !strings.Contains(err.Error(), c.contains) {
			t.Errorf("src %q: error %q, want prefix %q containing %q", c.src, err, prefix, c.contains)
		}
		if want := fmt.Sprintf(":%d:%d:", c.line, c.col); !strings.Contains(err.Error(), want) {
			t.Errorf("src %q: error %q lacks position %s", c.src, err, want)
		}
	}
}

func TestParseToleratesOlderEditionKeywords(t *testing.T) {
	facts := mustParse(t, "old.rs", "pub fn gate() -> i32 {\n    let async = 1;\n    async.max(0)\n}\nuse real::Dep;\n")
	if len(facts.Uses) != 1 || facts.Uses[0].Path != "real::Dep" {
		t.Errorf("uses = %+v", facts.Uses)
	}
	if _, err := ParseFacts("old.rs", []byte("fn f() { use broken::; }")); err == nil {
		t.Error("malformed use inside a function body accepted")
	}
}

const truncationSample = `#![cfg(test)]
#[path = "x.rs"]
pub(crate) mod a { use b::{c as d, e::*}; extern crate f as g; enum E { V } }
fn h() { let c = || { use i::j; }; }
cfg_if! { use hidden; }
const S: &str = "é\n";
`

func TestParseTruncatedInputsDoNotPanic(t *testing.T) {
	for i := 0; i <= len(truncationSample); i++ {
		if _, err := ParseFacts("trunc.rs", []byte(truncationSample[:i])); err != nil {
			t.Logf("first %d bytes: %v", i, err)
		}
	}
}

func FuzzParseFacts(f *testing.F) {
	for _, seed := range []string{
		truncationSample,
		"mod a;",
		"#[cfg(test)] mod tests { use x::Y; }",
		"use std::{fmt::{self, Display}, io};",
		"#[cfg(any(test, unix))] fn f() {}",
		"fn f() { use a::B; }",
	} {
		f.Add([]byte(seed))
	}
	f.Fuzz(func(t *testing.T, src []byte) {
		if _, err := ParseFacts("fuzz.rs", src); err != nil {
			t.Log(err)
		}
	})
}

func TestParseQualifiedPathRefs(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
pub fn f() { other_crate::g() }
fn lead() -> u8 { ::lead::x::y() }
fn skipped() {
    crate::a(); self::b(); super::c(); Self::d(); Vec::new(); <T as X>::e();
}
fn param(v: typed::Value) {}
#[test]
fn it_works() { dx_testing::script(); }
mod inner {
    fn h() { nested::k(); }
}
#[cfg(test)]
mod tests {
    fn h() { test_only::k(); }
}
`)
	var got []string
	for _, ref := range facts.PathRefs {
		got = append(got, fmt.Sprintf("%s:%s:%v", ref.Path, ref.Scope, ref.CfgTest))
	}
	want := []string{
		"other_crate::false",
		"lead::false",
		"Self::false",
		"Vec::false",
		"typed::false",
		"dx_testing::true",
		"nested:inner:false",
		"test_only:tests:true",
	}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("path refs = %v, want %v", got, want)
	}
}

func TestParseFunctionBoundPathRefs(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", "pub fn a<T>(v: &T) where T: where_crate::Trait {}\npub fn b<T: generic_crate::Trait>(v: &T) {}\n")
	var got []string
	for _, ref := range facts.PathRefs {
		got = append(got, ref.Path)
	}
	if strings.Join(got, ",") != "where_crate,generic_crate" {
		t.Errorf("path refs = %v, want where_crate,generic_crate", got)
	}
}

func TestParseAttributeAndMacroPathRefs(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
#[derive(Debug, thiserror::Error)]
enum E { #[error(transparent)] Io(#[from] io_crate::Error) }
#[tokio::main]
async fn main() { anyhow::bail!("x"); }
#[cfg(test)]
mod tests {
    #[derive(test_derive::Fake)]
    struct S;
    fn h() { test_mac::m!(); }
}
`)
	var got []string
	for _, ref := range facts.PathRefs {
		got = append(got, fmt.Sprintf("%s:%v", ref.Path, ref.CfgTest))
	}
	want := []string{
		"thiserror:false",
		"io_crate:false",
		"tokio:false",
		"anyhow:false",
		"test_derive:true",
		"test_mac:true",
	}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("path refs = %v, want %v", got, want)
	}
}

func TestParseMacroArgumentPathRefs(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
#[test]
fn it_works() { assert_eq!(dx_path::f(), 1); }
fn prod() { let v = vec![other::g(), a::b::c()]; }
fn gen() -> TokenStream { quote! { ::serde::X, hidden::y() } }
macro_rules! m { () => { defined::f() }; }
fn nested() { println!("{}", x::y(format!("{}", deep::z()))); }
fn dollar() { m!($crate::f(), ::lead::g()); }
`)
	var got []string
	for _, ref := range facts.PathRefs {
		got = append(got, fmt.Sprintf("%s:%v", ref.Path, ref.CfgTest))
	}
	want := []string{
		"dx_path:true",
		"other:false",
		"a:false",
		"x:false",
		"deep:false",
		"lead:false",
	}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("path refs = %v, want %v", got, want)
	}
}

func TestParseAttributePathRefsFollowItemCfgTest(t *testing.T) {
	facts := mustParse(t, "src/lib.rs", `
#[cfg(test)]
#[derive(test_only::Fake)]
struct T;
#[derive(serde::Deserialize)]
struct C {
    #[serde(with = "humantime_serde")]
    a: u8,
    #[serde(deserialize_with = "de_crate::f", default = "util::d::e")]
    b: u8,
    #[serde(rename = "not_a_crate", default = "local_fn", with = "has space")]
    c: u8,
}
#[cfg(test)]
#[serde(with = "test_serde")]
struct D;
`)
	var got []string
	for _, ref := range facts.PathRefs {
		got = append(got, fmt.Sprintf("%s:%v", ref.Path, ref.CfgTest))
	}
	want := []string{
		"test_only:true",
		"serde:false",
		"humantime_serde:false",
		"de_crate:false",
		"util:false",
		"test_serde:true",
	}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("path refs = %v, want %v", got, want)
	}
}

func TestParseIncludes(t *testing.T) {
	cases := map[string]struct {
		src  string
		want []IncludeRef
	}{
		"const":                     {"const A: &str = include_str!(\"a.txt\");\n", []IncludeRef{{Path: "a.txt"}}},
		"raw string":                {"static A: &[u8] = include_bytes!(r#\"a.bin\"#,);\n", []IncludeRef{{Path: "a.bin"}}},
		"qualified":                 {"const A: &str = std::include_str!(\"a.txt\");\n", []IncludeRef{{Path: "a.txt"}}},
		"item":                      {"include!(\"a.in\");\n", []IncludeRef{{Path: "a.in"}}},
		"macro argument":            {"fn f() { println!(\"{}\", include_str!(\"a.txt\")); }\n", []IncludeRef{{Path: "a.txt"}}},
		"crate doc":                 {"#![doc = include_str!(\"../README.md\")]\n", []IncludeRef{{Path: "../README.md"}}},
		"item doc":                  {"#[cfg_attr(doc, doc = include_str!(\"a.md\"))]\npub struct S;\n", []IncludeRef{{Path: "a.md"}}},
		"inline module":             {"mod m { const A: &str = include_str!(\"a.txt\"); }\n", []IncludeRef{{Path: "a.txt"}}},
		"test scope":                {"#[cfg(test)]\nmod tests { const A: &str = include_str!(\"a.txt\"); }\n", []IncludeRef{{Path: "a.txt", CfgTest: true}}},
		"built path":                {"include!(concat!(env!(\"OUT_DIR\"), \"/a.rs\"));\n", nil},
		"package folder":            {"const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/a.txt\"));\n", []IncludeRef{{Path: "/a.txt", FromManifest: true}}},
		"package folder in parts":   {"fn f() { g(include_bytes!(std::concat!(env!(\"CARGO_MANIFEST_DIR\",), \"/t\", r\"/a.bin\",),)); }\n", []IncludeRef{{Path: "/t/a.bin", FromManifest: true}}},
		"package folder in a doc":   {"#![doc = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/README.md\"))]\n", []IncludeRef{{Path: "/README.md", FromManifest: true}}},
		"beside the package folder": {"const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"a.txt\"));\n", nil},
		"package folder, open end":  {"const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/\", env!(\"NAME\")));\n", nil},
		"quoted code":               {"fn f() { quote!(include_str!(\"a.txt\")); }\n", nil},
		"comment":                   {"// include_str!(\"a.txt\")\n", nil},
	}
	for name, tc := range cases {
		t.Run(name, func(t *testing.T) {
			facts, err := ParseFacts("lib.rs", []byte(tc.src))
			if err != nil {
				t.Fatal(err)
			}
			if got := slices.Compact(facts.Includes); !slices.Equal(got, tc.want) {
				t.Errorf("includes = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestParseManifestDirUse(t *testing.T) {
	const include = "const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/a.txt\"));\n"
	for name, tc := range map[string]struct {
		src            string
		included, kept bool
	}{
		"include":          {include, true, false},
		"unknown file":     {"const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/\", env!(\"NAME\")));\n", true, false},
		"inline module":    {"mod m { " + include + "}\n", true, false},
		"item macro":       {"m!(A, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/a.txt\")));\n", true, false},
		"value":            {"const D: &str = env!(\"CARGO_MANIFEST_DIR\");\n", false, true},
		"optional value":   {"fn f() { g(option_env!(\"CARGO_MANIFEST_DIR\")); }\n", false, true},
		"value in a macro": {"fn f() { println!(\"{}\", env!(\"CARGO_MANIFEST_DIR\")); }\n", false, true},
		"both":             {include + "mod m { const D: &str = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/a.txt\"); }\n", true, true},
		"other variable":   {"const D: &str = env!(\"CARGO_PKG_NAME\");\n", false, false},
		"at run time":      {"fn f() { std::env::var(\"CARGO_MANIFEST_DIR\"); }\n", false, false},
	} {
		t.Run(name, func(t *testing.T) {
			facts, err := ParseFacts("lib.rs", []byte(tc.src))
			if err != nil {
				t.Fatal(err)
			}
			if facts.IncludesManifestDir != tc.included || facts.KeepsManifestDir != tc.kept {
				t.Errorf("included = %v and kept = %v, want %v and %v", facts.IncludesManifestDir, facts.KeepsManifestDir, tc.included, tc.kept)
			}
		})
	}
}

func TestTestsOfCrate(t *testing.T) {
	for name, c := range map[string]struct {
		root, module      string
		unit, integration bool
	}{
		"nothing":                          {root: "fn f() {}\n"},
		"a test":                           {root: "#[test]\nfn t() {}\n", unit: true, integration: true},
		"a test for one system":            {root: "#[cfg(windows)]\n#[test]\nfn t() {}\n", unit: true, integration: true},
		"a benchmark in test scope":        {root: "#[cfg(test)]\nmod t {\n#[bench]\nfn b() {}\n}\n", unit: true, integration: true},
		"a helper in test scope":           {root: "#[cfg(test)]\nfn helper() { println!(); }\n"},
		"helpers in a test module":         {root: "#[cfg(test)]\nmod t {\nuse a::B;\n#[derive(Debug, Clone)]\n#[allow(dead_code)]\nstruct S;\nfn f() {}\n}\n"},
		"a macro value in a test module":   {root: "#[cfg(test)]\nmod t {\nconst S: &str = concat!(\"a\", \"b\");\n}\n"},
		"a test nested in a function":      {root: "fn f() {\n#[test]\nfn t() {}\n}\n"},
		"rstest in a test module":          {root: "#[cfg(test)]\nmod t {\n#[rstest]\nfn t() {}\n}\n", unit: true, integration: true},
		"proptest in a test module":        {root: "#[cfg(test)]\nmod t {\nproptest! {\n#[test]\nfn t(x in 0..9) {}\n}\n}\n", unit: true, integration: true},
		"a macro call in a test module":    {root: "#[cfg(test)]\nmod t {\nmake_tests!(a, b);\n}\n", unit: true, integration: true},
		"a derive in a test module":        {root: "#[cfg(test)]\nmod t {\n#[derive(TS)]\nstruct S;\n}\n", unit: true, integration: true},
		"a macro call outside test scope":  {root: "make_items!(a, b);\n", integration: true},
		"a derive outside test scope":      {root: "#[derive(TS)]\nstruct S;\n", integration: true},
		"a test in a test file":            {root: "#[cfg(test)]\nmod m;\n", module: "#[test]\nfn t() {}\n", unit: true, integration: true},
		"rstest in a test file":            {root: "#[cfg(test)]\nmod m;\n", module: "#[rstest]\nfn t() {}\n", unit: true, integration: true},
		"helpers in a test file":           {root: "#[cfg(test)]\nmod m;\n", module: "pub fn helper() {}\n"},
		"rstest in a file with inner cfg":  {root: "mod m;\n", module: "#![cfg(test)]\n#[rstest]\nfn t() {}\n", unit: true, integration: true},
		"helpers in a file with inner cfg": {root: "mod m;\n", module: "#![cfg(test)]\npub fn helper() {}\n"},
	} {
		t.Run(name, func(t *testing.T) {
			read, exists := memFS(map[string]string{"src/lib.rs": c.root, "src/m.rs": c.module})
			tree, err := LoadCrate("src/lib.rs", read, exists)
			if err != nil {
				t.Fatal(err)
			}
			if integration := mayHoldTests(tree); integration != c.integration {
				t.Errorf("integration = %v, want %v", integration, c.integration)
			}
			crate := crateRule(libraryKind, "a", "a", "src/lib.rs", tree, "", false)
			const lib = `rust_library(name = "a", srcs = ["src/lib.rs"], crate_root = "src/lib.rs")` + "\n"
			for build, want := range map[string]bool{
				"": c.unit,
				lib + `rust_test(name = "other", crate = ":b")`:                             c.unit,
				lib + `rust_test(name = "own", crate = ":a")`:                               c.integration,
				`rust_test(name = "own", srcs = ["src/lib.rs"], crate_root = "src/lib.rs")`: c.integration,
			} {
				file, loadErr := rule.LoadData("BUILD.bazel", "", []byte(build))
				if loadErr != nil {
					t.Fatal(loadErr)
				}
				args := language.GenerateArgs{Config: config.New(), File: file}
				if got := needsUnitTest(args, crate, tree); got != want {
					t.Errorf("unit test = %v, want %v, with BUILD file %q", got, want, build)
				}
			}
		})
	}
}

func TestCratesThatOnlyMacrosOrCompanionsName(t *testing.T) {
	for source, want := range map[string]string{
		"macro_rules! m { () => { pastey::paste!{} } }\n":                 "pastey",
		"macro_rules! m { ($c:ident) => { $c::run(); $crate::own() } }\n": "",
		"use napi_derive::napi;\nuse napi::bindgen_prelude::*;\n":         "napi,napi_derive",
		"use napi_derive::napi;\nfn f() { napi::Error::new(); }\n":        "napi,napi_derive",
		"use other::napi;\nuse napi::bindgen_prelude::*;\n":               "other",
		"#[wasm_bindgen]\npub async fn f() {}\n":                          "wasm_bindgen_futures",
		"#[wasm_bindgen]\nimpl T { pub async fn f(&self) {} }\n":          "wasm_bindgen_futures",
		"#[wasm_bindgen::prelude::wasm_bindgen]\npub async fn f() {}\n":   "wasm_bindgen,wasm_bindgen_futures",
		"#[wasm_bindgen]\npub fn f() {}\nasync fn g() {}\n":               "",
		"use serde_derive::Deserialize;\n":                                "serde,serde_derive",
		"#[derive(serde_repr::Serialize_repr)]\nenum E { A }\n":           "serde,serde_repr",
		"#[cfg(test)]\nuse strum_macros::Display;\n":                      "strum",
	} {
		got := importsForEdition(map[string]*FileFacts{"src/lib.rs": mustParse(t, "src/lib.rs", source)}, "2021", "src/lib.rs")
		all := slices.Concat(got.production, got.pathRefs, got.macroRefs)
		slices.Sort(all)
		if joined := strings.Join(all, ","); joined != want {
			t.Errorf("%q: crates = %q, want %q", source, joined, want)
		}
	}
}
