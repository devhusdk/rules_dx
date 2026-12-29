package rust

import (
	"fmt"
	"reflect"
	"sort"
	"strings"
	"sync"
	"testing"
)

func TestDiscoverCrateRoots(t *testing.T) {
	files := []string{
		"tools/parser/src/lib.rs",
		"tools/parser/src/main.rs",
		"tools/parser/src/parser.rs",
		"tools/parser/tests/login.rs",
		"tools/parser/tests/login_test.rs",
		"tools/parser/tests/common/mod.rs",
		"tools/parser/tests/common.rs",
		"tools/parser/src/bin/serve/main.rs",
		"tools/parser/src/bin/serve/routes.rs",
		"tools/parser/src/bin/serve.rs",
		"tools/parser/src/bin/tool.rs",
		"tools/parser/src/bin/.hidden.rs",
		"tools/parser/examples/demo.rs",
		"tools/parser/benches/speed.rs",
		"tools/parser/build.rs",
		"other/src/lib.rs",
	}
	roots := DiscoverCrateRoots("tools/parser", files)
	if roots.LibRoot != "tools/parser/src/lib.rs" {
		t.Errorf("LibRoot = %q", roots.LibRoot)
	}
	if roots.BinRoot != "tools/parser/src/main.rs" {
		t.Errorf("BinRoot = %q", roots.BinRoot)
	}
	bins := []cargoRoot{{"serve", "src/bin/serve.rs"}, {"serve", "src/bin/serve/main.rs"}, {"tool", "src/bin/tool.rs"}}
	if !reflect.DeepEqual(roots.FoundBins, bins) {
		t.Errorf("FoundBins = %v, want %v", roots.FoundBins, bins)
	}
	want := []string{
		"tools/parser/tests/common.rs",
		"tools/parser/tests/login.rs",
		"tools/parser/tests/login_test.rs",
	}
	if strings.Join(roots.TestRoots, ",") != strings.Join(want, ",") {
		t.Errorf("TestRoots = %v, want %v", roots.TestRoots, want)
	}
}

func TestDiscoverNoRoots(t *testing.T) {
	roots := DiscoverCrateRoots("empty", []string{"empty/README.md", "empty/src/helper.rs"})
	if roots.HasRoots() {
		t.Errorf("expected no roots, got %+v", roots)
	}
}

func TestDiscoverRootDirectory(t *testing.T) {
	roots := DiscoverCrateRoots(".", []string{"src/lib.rs", "tests/smoke.rs"})
	if roots.LibRoot != "src/lib.rs" || len(roots.TestRoots) != 1 {
		t.Errorf("roots = %+v", roots)
	}
}

func TestShapeLibAndBin(t *testing.T) {
	roots := CrateRoots{Dir: "tools/parser", LibRoot: "tools/parser/src/lib.rs", BinRoot: "tools/parser/src/main.rs"}
	shape, err := ShapeCrate(roots)
	if err != nil {
		t.Fatal(err)
	}
	want := []BinaryTarget{{Name: "parser_bin", Crate: "parser", Test: "parser_bin_test", Root: "tools/parser/src/main.rs"}}
	if shape.Name != "parser" || shape.LibTarget != "parser" || !reflect.DeepEqual(shape.Binaries, want) {
		t.Errorf("shape = %+v", shape)
	}
	if len(shape.Tests) != 0 {
		t.Errorf("tests = %+v", shape.Tests)
	}
}

func TestShapeBinOnlyOwnsName(t *testing.T) {
	roots := CrateRoots{Dir: "tools/tool", BinRoot: "tools/tool/src/main.rs"}
	shape, err := ShapeCrate(roots)
	if err != nil {
		t.Fatal(err)
	}
	want := []BinaryTarget{{Name: "tool", Crate: "tool", Test: "tool_test", Root: "tools/tool/src/main.rs"}}
	if !reflect.DeepEqual(shape.Binaries, want) || shape.LibTarget != "" {
		t.Errorf("shape = %+v", shape)
	}
}

func TestShapeFoundBinaries(t *testing.T) {
	for _, tc := range []struct {
		name string
		dir  string
		lib  string
		bin  cargoRoot
		want BinaryTarget
	}{
		{"named after the file", "tools/parser", "", cargoRoot{"dx-tool", "src/bin/dx-tool.rs"}, BinaryTarget{Name: "dx_tool", Crate: "dx_tool", Test: "dx_tool_bin_test", Root: "tools/parser/src/bin/dx-tool.rs"}},
		{"beside a library of its name", "tools/parser", "tools/parser/src/lib.rs", cargoRoot{"parser", "src/bin/parser/main.rs"}, BinaryTarget{Name: "parser_bin", Crate: "parser", Test: "parser_bin_test", Root: "tools/parser/src/bin/parser/main.rs"}},
		{"at a workspace root without a module name", "", "", cargoRoot{"tool", "src/bin/tool.rs"}, BinaryTarget{Name: "tool", Crate: "tool", Test: "tool_bin_test", Root: "src/bin/tool.rs"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			shape, err := ShapeCrate(CrateRoots{Dir: tc.dir, LibRoot: tc.lib, FoundBins: []cargoRoot{tc.bin}})
			if err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(shape.Binaries, []BinaryTarget{tc.want}) {
				t.Errorf("binaries = %+v, want %+v", shape.Binaries, tc.want)
			}
		})
	}
	if _, err := ShapeCrate(CrateRoots{Dir: "tools/parser", FoundBins: []cargoRoot{{"---", "src/bin/---.rs"}}}); err == nil {
		t.Error("invalid binary name accepted")
	}
}

func TestShapeIntegrationTests(t *testing.T) {
	roots := CrateRoots{
		Dir:       "crates/app",
		LibRoot:   "crates/app/src/lib.rs",
		TestRoots: []string{"crates/app/tests/login.rs", "crates/app/tests/login_test.rs"},
	}
	_, err := ShapeCrate(roots)
	if err == nil {
		t.Error("expected collision between login.rs and login_test.rs")
	} else if !strings.Contains(err.Error(), "login_test") {
		t.Errorf("wrong error: %v", err)
	}
}

func TestShapeRootUsesModuleName(t *testing.T) {
	roots := CrateRoots{Dir: "", RootName: "my_project", LibRoot: "src/lib.rs"}
	shape, err := ShapeCrate(roots)
	if err != nil {
		t.Fatal(err)
	}
	if shape.Name != "my_project" || shape.LibTarget != "my_project" {
		t.Errorf("unexpected shape: %+v", shape)
	}
}

func TestShapeRootWithoutModuleNameFails(t *testing.T) {
	roots := CrateRoots{Dir: "", LibRoot: "src/lib.rs"}
	if _, err := ShapeCrate(roots); err == nil {
		t.Error("workspace root without a module name must fail")
	}
}

func TestShapeInvalidNamesFail(t *testing.T) {
	if _, err := ShapeCrate(CrateRoots{Dir: "crates/---", LibRoot: "crates/---/src/lib.rs"}); err == nil {
		t.Error("invalid crate directory name accepted")
	}
	if _, err := ShapeCrate(CrateRoots{Dir: "crates/app", TestRoots: []string{"crates/app/tests/---.rs"}}); err == nil {
		t.Error("invalid integration test name accepted")
	}
}

func TestShapeEmptyDir(t *testing.T) {
	shape, err := ShapeCrate(CrateRoots{Dir: "empty"})
	if err != nil {
		t.Fatal(err)
	}
	if shape.LibTarget != "" || len(shape.Binaries) != 0 || len(shape.Tests) != 0 {
		t.Errorf("empty dir must shape to nothing: %+v", shape)
	}
}

func memFS(files map[string]string) (func(string) ([]byte, error), func(string) bool) {
	read := func(p string) ([]byte, error) {
		c, ok := files[p]
		if !ok {
			return nil, fmt.Errorf("missing: %s", p)
		}
		return []byte(c), nil
	}
	exists := func(p string) bool {
		_, ok := files[p]
		return ok
	}
	return read, exists
}

func TestLoadCrateTree(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs":            "mod parser;\n#[path = \"custom/x.rs\"] mod x;\nmod r#type;\nmod inline {\n use inner::Dep;\n}\n",
		"a/src/parser.rs":         "mod lexer;\n",
		"a/src/parser/lexer.rs":   "use std::fmt::Debug;\n",
		"a/src/custom/x.rs":       "mod sibling;\n",
		"a/src/custom/sibling.rs": "",
		"a/src/type.rs":           "mod r#match { mod arm; }\n",
		"a/src/type/match/arm.rs": "",
	}
	read, exists := memFS(files)
	owned, err := LoadCrate("a/src/lib.rs", read, exists)
	if err != nil {
		t.Fatal(err)
	}
	for file := range files {
		if _, ok := owned[file]; !ok {
			t.Errorf("missing owned file %s (owned=%v)", file, keys(owned))
		}
	}
}

func TestLoadCrateInlineModuleChildren(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs":             "mod outer { mod child; }\nmod foo;\nmod n { #[path = \"p.rs\"] mod q; }\n",
		"a/src/foo.rs":             "mod outer { mod child; }\n#[path = \"d\"] mod x { mod y; }\n",
		"a/src/outer/child.rs":     "",
		"a/src/foo/outer/child.rs": "",
		"a/src/n/p.rs":             "",
		"a/src/d/y.rs":             "",
		"a/src/child.rs":           "",
	}
	read, exists := memFS(files)
	owned, err := LoadCrate("a/src/lib.rs", read, exists)
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"a/src/d/y.rs", "a/src/foo.rs", "a/src/foo/outer/child.rs", "a/src/lib.rs", "a/src/n/p.rs", "a/src/outer/child.rs"}
	got := keys(owned)
	sort.Strings(got)
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("owned = %v, want %v", got, want)
	}
	if _, ok := owned["a/src/child.rs"]; ok {
		t.Error("decoy a/src/child.rs must not be owned")
	}
}

func TestLoadCrateInlineModuleOrphanFails(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs":   "mod outer { mod child; }\n",
		"a/src/child.rs": "",
	}
	read, exists := memFS(files)
	_, err := LoadCrate("a/src/lib.rs", read, exists)
	if err == nil {
		t.Fatal("inline child without a/src/outer/child.rs must fail")
	}
	if !strings.Contains(err.Error(), "orphan module") || !strings.Contains(err.Error(), "a/src/outer/child.rs") {
		t.Errorf("wrong error: %v", err)
	}
}

func TestLoadCrateOrphanFails(t *testing.T) {
	files := map[string]string{"a/src/lib.rs": "mod missing;\n"}
	read, exists := memFS(files)
	if _, err := LoadCrate("a/src/lib.rs", read, exists); err == nil {
		t.Error("orphan module must fail")
	} else if !strings.Contains(err.Error(), "orphan module") {
		t.Errorf("wrong error: %v", err)
	}
}

func TestLoadCrateAmbiguousFails(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs":     "mod dup;\n",
		"a/src/dup.rs":     "",
		"a/src/dup/mod.rs": "",
	}
	read, exists := memFS(files)
	if _, err := LoadCrate("a/src/lib.rs", read, exists); err == nil {
		t.Error("foo.rs vs foo/mod.rs ambiguity must fail")
	} else if !strings.Contains(err.Error(), "ambiguous module") {
		t.Errorf("wrong error: %v", err)
	}
}

func TestLoadCrateAmbiguousCfgNamesOwnedFile(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs": "mod sub;\n",
		"a/src/sub.rs": "fn ok() {}\n\n#[cfg_attr(test, ignore)]\nfn bad() {}\n",
	}
	read, exists := memFS(files)
	_, err := LoadCrate("a/src/lib.rs", read, exists)
	if err == nil || !strings.Contains(err.Error(), "a/src/sub.rs:3:") || strings.Contains(err.Error(), "a/src/lib.rs") {
		t.Errorf("wrong error: %v", err)
	}
}

func TestLoadCrateCycleFails(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs": "mod a;\n",
		"a/src/a.rs":   "#[path = \"lib.rs\"] mod again;\n",
	}
	read, exists := memFS(files)
	if _, err := LoadCrate("a/src/lib.rs", read, exists); err == nil {
		t.Error("module cycle must fail")
	} else if !strings.Contains(err.Error(), "module cycle") {
		t.Errorf("wrong error: %v", err)
	}
}

func TestLoadCrateReadAndParseFailures(t *testing.T) {
	if _, err := LoadCrate("missing.rs", func(string) ([]byte, error) { return nil, fmt.Errorf("denied") }, func(string) bool { return true }); err == nil || !strings.Contains(err.Error(), "cannot read") {
		t.Errorf("read error = %v", err)
	}
	files := map[string]string{"a/src/lib.rs": "mod;"}
	read, exists := memFS(files)
	if _, err := LoadCrate("a/src/lib.rs", read, exists); err == nil || !strings.Contains(err.Error(), "expected module name") {
		t.Errorf("parse error = %v", err)
	}
}

func TestCrateSourcesParseSharedModuleOnce(t *testing.T) {
	files := map[string]string{
		"a/tests/one.rs":        "#[cfg(test)]\nmod common;\n",
		"a/tests/two.rs":        "mod common;\n",
		"a/tests/common/mod.rs": "use helper::Thing;\n",
	}
	read, exists := memFS(files)
	reads := map[string]int{}
	sources := newCrateSources(func(p string) ([]byte, error) {
		reads[p]++
		return read(p)
	})
	one, err := sources.load("a/tests/one.rs", exists)
	if err != nil {
		t.Fatal(err)
	}
	two, err := sources.load("a/tests/two.rs", exists)
	if err != nil {
		t.Fatal(err)
	}
	if n := reads["a/tests/common/mod.rs"]; n != 1 {
		t.Errorf("shared module read %d times, want 1", n)
	}
	shared := "a/tests/common/mod.rs"
	if !one[shared].Uses[0].CfgTest || !one[shared].TestOnly {
		t.Errorf("under #[cfg(test)] mod: %+v", one[shared])
	}
	if two[shared].Uses[0].CfgTest || two[shared].TestOnly || two[shared].CfgTest {
		t.Errorf("one root's test context leaked into another: %+v", two[shared])
	}
	if _, loadErr := sources.load("a/tests/missing.rs", exists); loadErr == nil || !strings.Contains(loadErr.Error(), "cannot read owned module a/tests/missing.rs") {
		t.Errorf("read error = %v", loadErr)
	}
}

func TestLoadCrateDuplicateInclusionFails(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs":    "#[path = \"shared.rs\"] mod one; #[path = \"shared.rs\"] mod two;",
		"a/src/shared.rs": "",
	}
	read, exists := memFS(files)
	if _, err := LoadCrate("a/src/lib.rs", read, exists); err == nil || !strings.Contains(err.Error(), "duplicate module inclusion") {
		t.Errorf("duplicate inclusion error = %v", err)
	}
}

func TestLoadCrateNestedParseFailure(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs":   "mod child;",
		"a/src/child.rs": "use missing",
	}
	read, exists := memFS(files)
	if _, err := LoadCrate("a/src/lib.rs", read, exists); err == nil || !strings.Contains(err.Error(), "unterminated") {
		t.Errorf("nested parse error = %v", err)
	}
}

func TestLoadCrateTestScopeAndRootPath(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs":          "#[cfg(test)] mod tests;\n#[path = \"/shared.rs\"] mod shared;\n",
		"a/src/tests.rs":        "mod nested; use dev_only::Thing; extern crate dev_extern;\n",
		"a/src/tests/nested.rs": "",
		"shared.rs":             "",
	}
	read, exists := memFS(files)
	owned, err := LoadCrate("a/src/lib.rs", read, exists)
	if err != nil {
		t.Fatal(err)
	}
	tests := owned["a/src/tests.rs"]
	if !tests.Modules[0].CfgTest || !tests.Uses[0].CfgTest || !tests.Externs[0].CfgTest || joinRel(".", "x.rs") != "x.rs" || joinRel("a", "/x.rs") != "x.rs" {
		t.Errorf("test propagation or root path failed: %+v", owned)
	}
}

func TestLoadCrateTestOnly(t *testing.T) {
	files := map[string]string{
		"a/src/lib.rs": "#![doc = \"x\"]\n#[cfg(test)] mod tests;\nmod prod;\n#[cfg(test)] mod t { mod inner; }\n" +
			"#[cfg(test)]\n#[path = \"fixtures/p.rs\"]\nmod pathed;\nmod inner_only;\n",
		"a/src/tests.rs":               "mod nested;\n",
		"a/src/tests/nested.rs":        "mod deeper;\n",
		"a/src/tests/nested/deeper.rs": "",
		"a/src/prod.rs":                "#[cfg(test)] mod prod_tests;\nmod helper;\n",
		"a/src/prod/prod_tests.rs":     "",
		"a/src/prod/helper.rs":         "",
		"a/src/t/inner.rs":             "",
		"a/src/fixtures/p.rs":          "",
		"a/src/inner_only.rs":          "#![cfg(test)]\nmod child;\n",
		"a/src/inner_only/child.rs":    "",
	}
	read, exists := memFS(files)
	owned, err := LoadCrate("a/src/lib.rs", read, exists)
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{
		"a/src/lib.rs":                 false,
		"a/src/tests.rs":               true,
		"a/src/tests/nested.rs":        true,
		"a/src/tests/nested/deeper.rs": true,
		"a/src/prod.rs":                false,
		"a/src/prod/prod_tests.rs":     true,
		"a/src/prod/helper.rs":         false,
		"a/src/t/inner.rs":             true,
		"a/src/fixtures/p.rs":          true,
		"a/src/inner_only.rs":          false,
		"a/src/inner_only/child.rs":    false,
	}
	if len(owned) != len(want) {
		t.Fatalf("owned = %v, want %d files", keys(owned), len(want))
	}
	for file, testOnly := range want {
		facts := owned[file]
		if facts == nil {
			t.Errorf("%s not owned", file)
			continue
		}
		if facts.TestOnly != testOnly {
			t.Errorf("%s TestOnly = %v, want %v", file, facts.TestOnly, testOnly)
		}
	}
	if !owned["a/src/inner_only/child.rs"].CfgTest || !owned["a/src/inner_only.rs"].Modules[0].CfgTest {
		t.Errorf("inner cfg(test) does not mark its modules as test scope")
	}
}

func keys(m map[string]*FileFacts) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	return out
}

func TestParsingAheadKeepsTheCrateAndItsErrors(t *testing.T) {
	const root = "a/src/lib.rs"
	for name, files := range map[string]map[string]string{
		"nested modules":   {root: "mod x;\nmod y { mod z; }", "a/src/x.rs": "mod deep;", "a/src/x/deep.rs": "use serde::Value;", "a/src/y/z.rs": ""},
		"moved module":     {root: "#[path = \"other/m.rs\"]\nmod m;", "a/src/other/m.rs": "mod n;", "a/src/other/n.rs": ""},
		"broken module":    {root: "mod x;", "a/src/x.rs": "mod ;"},
		"missing module":   {root: "mod x;"},
		"ambiguous module": {root: "mod x;", "a/src/x.rs": "", "a/src/x/mod.rs": ""},
		"module cycle":     {root: "#[path = \"lib.rs\"]\nmod again;"},
	} {
		t.Run(name, func(t *testing.T) {
			var mu sync.Mutex
			reads := make(map[string]int)
			read := func(file string) ([]byte, error) {
				mu.Lock()
				defer mu.Unlock()
				reads[file]++
				return []byte(files[file]), nil
			}
			exists := func(file string) bool { _, ok := files[file]; return ok }
			want, wantErr := LoadCrate(root, read, exists)

			clear(reads)
			sources := newCrateSources(read)
			sources.parseAhead([]string{root, root}, exists)
			got, gotErr := sources.load(root, exists)
			if !reflect.DeepEqual(got, want) || fmt.Sprint(gotErr) != fmt.Sprint(wantErr) {
				t.Errorf("after parsing ahead: %v, %v; want %v, %v", got, gotErr, want, wantErr)
			}
			for file, count := range reads {
				if count != 1 {
					t.Errorf("read %s %d times, want once", file, count)
				}
			}
		})
	}
}

func LoadCrate(root string, read func(string) ([]byte, error), exists func(string) bool) (map[string]*FileFacts, error) {
	return newCrateSources(read).load(root, exists)
}
