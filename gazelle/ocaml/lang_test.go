package ocaml

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func repoConfig(root string) *config.Config {
	c := config.New()
	c.RepoRoot = root
	c.ValidBuildFileNames = config.DefaultValidBuildFileNames
	return c
}

func TestGenerateModules(t *testing.T) {
	lang := NewLanguage()
	res := lang.GenerateRules(language.GenerateArgs{
		Config:       repoConfig(t.TempDir()),
		Rel:          "pkg",
		RegularFiles: []string{"b.ml", "a.ml", "a.mli", "orphan.mli", "notes.txt"},
	})
	if len(res.Gen) != 2 {
		t.Fatalf("got %d rules, want 2", len(res.Gen))
	}
	a, b := res.Gen[0], res.Gen[1]
	if a.Name() != "a" || a.AttrString("src") != "a.ml" || a.AttrString("sig") != "a.mli" {
		t.Errorf("bad a rule: %v", a.Name())
	}
	if b.Name() != "b" || b.AttrString("sig") != "" {
		t.Errorf("bad b rule: %v", b.Name())
	}
	if len(res.Imports) != 2 || res.Imports[0] != nil {
		t.Errorf("imports must stay empty: %v", res.Imports)
	}
}

func TestNoSourcesNoRules(t *testing.T) {
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", RegularFiles: []string{"x.txt"}})
	if len(res.Gen) != 0 {
		t.Fatalf("got %d rules", len(res.Gen))
	}
}

func TestGenerateSkipsPackageOwnedByAncestor(t *testing.T) {
	root := t.TempDir()
	build := `ocaml_module(name = "a", src = "pkg/a.ml")`
	if err := os.WriteFile(filepath.Join(root, "BUILD.bazel"), []byte(build), 0o644); err != nil {
		t.Fatal(err)
	}
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(root), Rel: "pkg", RegularFiles: []string{"a.ml"}})
	if len(res.Gen) != 0 {
		t.Fatalf("got %d rules, want none under an ancestor-owned package", len(res.Gen))
	}
	if got := common.TakeAncestorOwned(); len(got) != 1 || got[0].Package != "pkg" || got[0].Rule != "//:a" {
		t.Fatalf("notices = %v, want pkg owned by //:a", got)
	}
}

func ocamlFile(t *testing.T, build string) *rule.File {
	t.Helper()
	f, err := rule.LoadData("BUILD.bazel", "pkg", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	return f
}

func emptyNames(res language.GenerateResult) []string {
	var names []string
	for _, r := range res.Empty {
		names = append(names, r.Name())
	}
	return names
}

func TestGenerateSkipsSourcesClaimedByOtherKinds(t *testing.T) {
	file := ocamlFile(t, `ocaml_binary(name = "fuzz_bin", main = "fuzz.ml")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Rel: "pkg", File: file, RegularFiles: []string{"fuzz.ml", "lib.ml"}})
	if len(res.Gen) != 1 || res.Gen[0].Name() != "lib" {
		t.Fatalf("gen = %v, want only lib", res.Gen)
	}
}

func TestGenerateKeepsModulesWithGeneratedSrc(t *testing.T) {
	file := ocamlFile(t, `genrule(name = "gen", outs = ["made.ml"])
ocaml_module(name = "made", src = "made.ml")
ocaml_module(name = "ext", src = "@dep//:ext.ml")
ocaml_module(name = "sub", src = "sub/x.ml")
ocaml_module(name = "gone", src = "gone.ml")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Rel: "pkg", File: file, RegularFiles: []string{"x.txt"}})
	if got := emptyNames(res); len(got) != 1 || got[0] != "gone" {
		t.Fatalf("stale = %v, want [gone]", got)
	}
}

func TestGenerateTests(t *testing.T) {
	for _, tc := range []struct {
		name, build string
		files       []string
		want        map[string]string
	}{
		{"new", ``, []string{"a_test.ml", "a_test.mli"}, map[string]string{"main": "a_test.ml", "sig": "a_test.mli", "size": "small"}},
		{"default main", `ocaml_test(name = "a_test")`, []string{"a_test.ml"}, map[string]string{"main": "", "size": "small"}},
		{"other test", `ocaml_test(name = "other", main = "a_test.ml")`, []string{"a_test.ml"}, nil},
		{"module", `ocaml_module(name = "helper", src = "a_test.ml")`, []string{"a_test.ml"}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", File: ocamlFile(t, tc.build), RegularFiles: tc.files})
			if len(res.Empty) != 0 {
				t.Errorf("stale = %v, want none", emptyNames(res))
			}
			if tc.want == nil {
				if len(res.Gen) != 0 {
					t.Fatalf("gen = %v, want none", res.Gen)
				}
				return
			}
			if len(res.Gen) != 1 || res.Gen[0].Kind() != TestKind || res.Gen[0].Name() != "a_test" {
				t.Fatalf("gen = %v, want the test a_test", res.Gen)
			}
			for attr, want := range tc.want {
				if got := res.Gen[0].AttrString(attr); got != want {
					t.Errorf("%s = %q, want %q", attr, got, want)
				}
			}
		})
	}
}

func TestExecutablesClaimTheirDefaultMain(t *testing.T) {
	file := ocamlFile(t, `ocaml_binary(name = "tool")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Rel: "pkg", File: file, RegularFiles: []string{"tool.ml"}})
	if len(res.Gen) != 0 {
		t.Fatalf("gen = %v, want no module for tool.ml", res.Gen)
	}
}

func TestDeletedDefaultMainIsStale(t *testing.T) {
	file := ocamlFile(t, `ocaml_test(name = "a_test")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Rel: "pkg", File: file, RegularFiles: []string{"x.txt"}})
	if got := emptyNames(res); len(got) != 1 || got[0] != "a_test" {
		t.Fatalf("stale = %v, want [a_test]", got)
	}
}
