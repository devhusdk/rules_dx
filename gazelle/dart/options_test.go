package dart

import (
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestRootConfig(t *testing.T) {
	const manifest = "name: greet\ndev_dependencies:\n  lints: any\n  strict: any\n"
	const written = "dart_config(\n    name = \"mine\",\n    src = \"analysis_options.yaml\",\n)\n"
	for name, tc := range map[string]struct {
		rel     string
		options string
		pubspec string
		build   string
		want    string
		empty   string
		roots   []string
		err     string
	}{
		"one include":            {options: "include: package:lints/core.yaml\n", pubspec: manifest, want: "analysis_options", roots: []string{"lints"}},
		"a list of includes":     {options: "include:\n  - package:lints/core.yaml\n  - own.yaml\n  - package:strict/all.yaml\n", pubspec: manifest, want: "analysis_options", roots: []string{"lints", "strict"}},
		"no pubspec at the root": {options: "include: package:lints/core.yaml\n", want: "analysis_options", roots: []string{"lints"}},
		"a written name":         {options: "include: package:lints/core.yaml\n", pubspec: manifest, build: written, want: "mine", roots: []string{"lints"}},
		"an include that went":   {options: "linter:\n", pubspec: manifest, build: written, want: "mine"},
		"a file that went":       {pubspec: manifest, build: written, empty: "mine"},
		"no include":             {options: "linter:\n", pubspec: manifest},
		"below the root":         {rel: "pkg", options: "include: package:lints/core.yaml\n", pubspec: manifest},
		"undeclared":             {options: "include: package:other/core.yaml\n", pubspec: manifest, err: "dart: analysis_options.yaml includes package:other, which pubspec.yaml does not declare; add it to dev_dependencies"},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			dir := filepath.Join(root, tc.rel)
			files := map[string]string{}
			for file, content := range map[string]string{optionsFile: tc.options, pubManifestFile: tc.pubspec} {
				if content != "" {
					files[file] = content
				}
			}
			args := language.GenerateArgs{Config: &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}}, Dir: dir, Rel: tc.rel, RegularFiles: treetest.Write(t, dir, files)}
			if tc.build != "" {
				file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), tc.rel, []byte(tc.build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = file
			}
			reporter := common.NewSingleLang(common.SingleLangSpec{LanguageName: languageName})
			result := addRootConfig(args, language.GenerateResult{}, reporter)
			if got := strings.Join(reporter.Errors(), "\n"); got != tc.err {
				t.Fatalf("errors %q, want %q", got, tc.err)
			}
			if tc.err != "" {
				return
			}
			var got, empty string
			var roots []string
			for i, r := range result.Gen {
				got = r.Name()
				refs, _ := common.UnwrapRefImportSet(result.Imports[i])
				roots = common.RefRoots(refs)
			}
			for _, r := range result.Empty {
				empty = r.Name()
			}
			if got != tc.want || empty != tc.empty || !slices.Equal(roots, tc.roots) {
				t.Errorf("got %q with %v, empty %q; want %q with %v, empty %q", got, roots, empty, tc.want, tc.roots, tc.empty)
			}
		})
	}
}
