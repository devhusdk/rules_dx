package rust

import (
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func stderrOf(t *testing.T, run func()) []string {
	t.Helper()
	file, err := os.Create(filepath.Join(t.TempDir(), "stderr"))
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	original := os.Stderr
	os.Stderr = file
	defer func() { os.Stderr = original }()
	run()
	content, err := os.ReadFile(file.Name())
	if err != nil {
		t.Fatal(err)
	}
	return slices.Collect(strings.Lines(string(content)))
}

func TestGenerateStopsOnlyForUnreadableFilesItNeeds(t *testing.T) {
	link := func(target string) func(string) error {
		return func(name string) error { return os.Symlink(target, name) }
	}
	lock := func(name string) error { return os.Chmod(name, 0) }
	unlessRoot := func(prefix string) []string {
		if os.Geteuid() == 0 {
			return nil
		}
		return []string{prefix}
	}
	listing := "\nreal_source_target(\n    name = \"corpus_toml\",\n    toml_srcs = [\"data/x.toml\"],\n)\n"
	for _, tc := range []struct {
		name, rules string
		file        string
		odd         func(name string) error
		notes       []string
		errors      []string
	}{
		{"all readable", "", "", nil, nil, nil},
		{"Starlark link to a directory", "", "fixtures/a/dir.bzl", link("."), nil, nil},
		{"TOML link to a directory", "", "dir.toml", link("fixtures"), nil, nil},
		{"Rust link to a directory", "", "lib.rs", link("fixtures"), nil, nil},
		{"Markdown link to itself", "", "loop.md", link("loop.md"), nil, nil},
		{"Rust link to itself", "", "lib.rs", link("lib.rs"), nil, nil},
		{"BUILD link to a directory", "", "fixtures/BUILD", link("a"), nil, nil},
		{"BUILD link to itself", "", "fixtures/BUILD", link("BUILD"), nil, nil},
		{"folder no rule lists", "", "data", lock, unlessRoot("rust: skipped data: "), nil},
		{"folder a rule lists", listing, "data", lock, nil, unlessRoot("rust: : open ")},
		{"folder in a fixture", "", "fixtures/a/shut", lock, unlessRoot("rust: skipped fixtures/a/shut: "), nil},
		{"fixture BUILD", "", "fixtures/a/BUILD.bazel", lock, unlessRoot("rust: skipped fixtures/a/BUILD.bazel: "), unlessRoot("rust: fixtures/a: read BUILD.bazel: ")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := "# gazelle:exclude fixtures\n# gazelle:exclude data\n" + tc.rules
			args := fixture.Args(t, "", map[string]string{"BUILD.bazel": build, "fixtures/a/BUILD.bazel": "", "fixtures/a/defs.bzl": ""}, []string{"BUILD.bazel"})
			for _, dir := range []string{"data", "fixtures/a/shut"} {
				if err := os.Mkdir(filepath.Join(args.Dir, dir), 0o755); err != nil {
					t.Fatal(err)
				}
			}
			if tc.odd != nil {
				if err := tc.odd(filepath.Join(args.Dir, tc.file)); err != nil {
					t.Fatal(err)
				}
			}
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), "", []byte(build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			args.Config.Exts = map[string]interface{}{languageName: &rustConfig{corpus: true}}
			l := &rustLang{}
			listed := map[string][]string{}
			notes := stderrOf(t, func() {
				for _, r := range l.GenerateRules(args).Gen {
					listed[r.Name()] = r.AttrStrings("starlark_srcs")
				}
			})
			var errors []string
			for _, e := range l.errors {
				errors = append(errors, e.Message)
			}
			for _, check := range []struct{ got, want []string }{{notes, tc.notes}, {errors, tc.errors}} {
				if !slices.EqualFunc(check.got, check.want, strings.HasPrefix) {
					t.Errorf("messages = %q, want %q", check.got, check.want)
				}
			}
			want := map[string][]string{"corpus_starlark": {"//fixtures/a:BUILD.bazel", "//fixtures/a:defs.bzl", "BUILD.bazel"}}
			if tc.errors == nil && !maps.EqualFunc(listed, want, slices.Equal) {
				t.Errorf("rules = %v, want %v", listed, want)
			}
		})
	}
}
