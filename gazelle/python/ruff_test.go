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

func TestRuffHintDroppedWhenInitOwnsConfig(t *testing.T) {
	existing := rule.NewRule(libraryKind, "lib")
	existing.SetAttr("aspect_hints", []string{"//:user_hint", "//:ruff_config"})
	got := withRuffHint(config.New(), existing, &ruffState{rel: "", initOwned: true}, "pkg")
	if strings.Join(got, ",") != "//:user_hint" {
		t.Errorf("hints = %v, want only the user hint", got)
	}
	existing.SetAttr("aspect_hints", []string{":ruff_config"})
	if rootHints := withRuffHint(config.New(), existing, &ruffState{rel: "", initOwned: true}, ""); len(rootHints) != 0 {
		t.Errorf("root hints = %v, want none", rootHints)
	}
}

func TestRuffHintKeptForNestedOverrideWhenInitOwned(t *testing.T) {
	root := t.TempDir()
	writeFile(t, filepath.Join(root, "ruff.toml"), "line-length = 100\n")
	writeFile(t, filepath.Join(root, "pkg", "ruff.toml"), "line-length = 80\n")
	writeFile(t, filepath.Join(root, ".dx", "bazelrc"), "common --repo_env=DX_FAMILIES=python\n")
	cfg := config.New()
	cfg.RepoRoot = root
	configureRuff(cfg, "", nil, nil)
	nested := cfg.Clone()
	configureRuff(nested, "pkg", nil, nil)
	if ruffAt(nested).initOwned {
		t.Fatal("nested override marked init-owned")
	}
	got := withRuffHint(nested, nil, ruffAt(nested), "pkg")
	if strings.Join(got, ",") != ":ruff_config" {
		t.Errorf("override hints = %v, want [:ruff_config]", got)
	}
}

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

func TestConfigureRuffInitOwned(t *testing.T) {
	for _, tc := range []struct {
		file, text, rc string
		want           bool
	}{
		{"ruff.toml", "line-length = 100\n", "common --repo_env=DX_FAMILIES=python\n", true},
		{"ruff.toml", "line-length = 100\n", "build --verbose_failures\n", false},
		{uvManifestFile, "[tool.ruff]\n", "common --repo_env=DX_FAMILIES=python\n", false},
	} {
		root := t.TempDir()
		writeFile(t, filepath.Join(root, tc.file), tc.text)
		writeFile(t, filepath.Join(root, ".dx", "bazelrc"), tc.rc)
		cfg := config.New()
		cfg.RepoRoot = root
		configureRuff(cfg, "", nil, nil)
		if got := ruffAt(cfg).initOwned; got != tc.want {
			t.Errorf("%s with %q: initOwned = %v, want %v", tc.file, tc.rc, got, tc.want)
		}
		if got := withRuffHint(cfg, nil, ruffAt(cfg), "pkg"); (len(got) == 0) != tc.want {
			t.Errorf("%s with %q: hints = %v", tc.file, tc.rc, got)
		}
	}
}

func TestUnreadablePyproject(t *testing.T) {
	const existing = "dx_tool_config(name = \"ruff_config\", src = \"pyproject.toml\", tool = \"ruff\")\n"
	for _, tc := range []struct {
		name    string
		rel     string
		files   map[string]string
		build   string
		wantErr bool
	}{
		{"sources below need it", "pkg", map[string]string{"a.py": "x = 1\n"}, "", true},
		{"an existing rule needs it", "", nil, existing, true},
		{"a nearer ruff.toml replaces it", "pkg", map[string]string{"a.py": "x = 1\n", "ruff.toml": ""}, "", false},
		{"nothing needs it", "", nil, "", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			writeFile(t, filepath.Join(root, uvManifestFile), "[tool.ruff\n")
			dir := filepath.Join(root, tc.rel)
			regular := treetest.Write(t, dir, tc.files)
			cfg := config.New()
			cfg.RepoRoot = root
			lang := newLang()
			lang.Configure(cfg, "", nil)
			if tc.rel != "" {
				cfg = cfg.Clone()
				lang.Configure(cfg, tc.rel, nil)
			}
			file, err := rule.LoadData("BUILD.bazel", tc.rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			result := lang.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: tc.rel, File: file, RegularFiles: regular})
			msg := strings.Join(lang.Errors(), "\n")
			if !tc.wantErr {
				if msg != "" {
					t.Errorf("errors = %q, want none", msg)
				}
				return
			}
			if !strings.Contains(msg, uvManifestFile) {
				t.Errorf("errors = %q, want the unreadable pyproject.toml", msg)
			}
			if len(result.Gen) != 0 || len(result.Empty) != 0 {
				t.Errorf("gen = %v, empty = %v, want neither", result.Gen, result.Empty)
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
