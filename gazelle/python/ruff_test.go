package python

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestRuffConfigKeepsHandwrittenData(t *testing.T) {
	const build = `dx_tool_config(
    name = "ruff_config",
    src = "ruff.toml",
    data = ["shared.toml"],
    tool = "ruff",
)
`
	root := t.TempDir()
	regular := treetest.Write(t, root, map[string]string{"ruff.toml": "extend = \"shared.toml\"\n", "shared.toml": ""})
	file, err := rule.LoadData("BUILD.bazel", "", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	cfg := config.New()
	cfg.RepoRoot = root
	configureRuff(cfg, "", file, nil)
	result := newLang().GenerateRules(language.GenerateArgs{Config: cfg, Dir: root, RegularFiles: regular, File: file})
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, pythonKinds, nil)
	if got := file.Rules[0].AttrStrings("data"); !slices.Equal(got, []string{"shared.toml"}) {
		t.Errorf("data = %v, want the handwritten [shared.toml]", got)
	}
}

func TestRuffHintsFollowWhoBindsTheConfig(t *testing.T) {
	const generated = "dx_tool_config(name = \"ruff_config\", src = \"ruff.toml\", tool = \"ruff\")\n"
	const manifest = "dx_tool_config(name = \"ruff_config\", src = \"pyproject.toml\", tool = \"ruff\")\n"
	const handwritten = "dx_tool_config(name = \"ruff_config\", src = \"strict.toml\", tool = \"ruff\")\n"
	for _, tc := range []struct {
		name       string
		byDx       bool
		files      []string
		root, pkg  string
		hints      []string
		want       []string
		generates  bool
		wantsStale bool
	}{
		{name: "the root file", files: []string{"ruff.toml"}, hints: []string{"//:user"}, want: []string{"//:user", "//:ruff_config"}},
		{name: "a nearer file wins", files: []string{"ruff.toml", "pkg/ruff.toml"}, want: []string{":ruff_config"}, generates: true},
		{name: "a hint that is there already", files: []string{"pkg/.ruff.toml"}, pkg: generated, hints: []string{"//pkg:ruff_config"}, want: []string{"//pkg:ruff_config"}, generates: true},
		{name: "pyproject.toml is not a ruff config", files: []string{"pyproject.toml"}},
		{name: "a rule for pyproject.toml goes away", files: []string{"pyproject.toml"}, root: manifest, hints: []string{"//:user", "//:ruff_config"}, want: []string{"//:user"}},
		{name: "a rule of a mapped kind goes away", files: []string{"pyproject.toml"}, root: strings.Replace(manifest, "dx_tool_config", "my_config", 1), hints: []string{"//:user", "//:ruff_config"}, want: []string{"//:user"}},
		{name: "dx binds the root and nested files", byDx: true, files: []string{"ruff.toml", "pkg/ruff.toml"}, root: generated, pkg: generated, hints: []string{"//:user", ":ruff_config", "//:ruff_config"}, want: []string{"//:user"}, wantsStale: true},
		{name: "a rule for a file of another name stays", byDx: true, files: []string{"ruff.toml"}, pkg: handwritten, hints: []string{":ruff_config"}, want: []string{":ruff_config"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			for _, name := range tc.files {
				writeFile(t, filepath.Join(root, name), "[tool.ruff]\n")
			}
			writeFile(t, filepath.Join(root, "pkg", "lib.py"), "x = 1\n")
			if tc.byDx {
				writeFile(t, filepath.Join(root, ".dx", "bazelrc"), "common --repo_env=DX_FAMILIES=python\n")
			}
			load := func(rel, text string) *rule.File {
				file, err := rule.LoadData("BUILD.bazel", rel, []byte(text))
				if err != nil {
					t.Fatal(err)
				}
				return file
			}
			cfg := config.New()
			cfg.RepoRoot = root
			cfg.KindMap = map[string]config.MappedKind{ruffKind: {FromKind: ruffKind, KindName: "my_config", KindLoad: "//:defs.bzl"}}
			newLang().Configure(cfg, "", load("", tc.root))
			nested := cfg.Clone()
			file := load("pkg", tc.pkg)
			newLang().Configure(nested, "pkg", file)
			existing := rule.NewRule(libraryKind, "lib")
			existing.SetAttr("aspect_hints", tc.hints)
			if got := withRuffHint(existing, ruffAt(nested), "pkg"); !slices.Equal(got, tc.want) {
				t.Errorf("hints = %v, want %v", got, tc.want)
			}
			result := newLang().GenerateRules(language.GenerateArgs{Config: nested, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file, RegularFiles: []string{"lib.py"}})
			isConfig := func(r *rule.Rule) bool { return r.Kind() == ruffKind }
			if got := slices.ContainsFunc(result.Gen, isConfig); got != tc.generates {
				t.Errorf("generates a ruff_config = %v, want %v", got, tc.generates)
			}
			if got := slices.ContainsFunc(result.Empty, isConfig); got != tc.wantsStale {
				t.Errorf("removes the ruff_config = %v, want %v", got, tc.wantsStale)
			}
		})
	}
}

func writeFile(t *testing.T, path, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}
