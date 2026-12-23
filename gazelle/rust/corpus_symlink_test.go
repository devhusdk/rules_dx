//go:build !windows

package rust

import (
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func stderrOf(t *testing.T, run func()) []string {
	t.Helper()
	file, err := os.Create(filepath.Join(t.TempDir(), "stderr"))
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		if closeErr := file.Close(); closeErr != nil {
			t.Error(closeErr)
		}
	}()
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
	listing := "\nreal_source_target(\n    name = \"corpus_sources\",\n    toml_srcs = [\"data/x.toml\"],\n)\n"
	for _, tc := range []struct {
		name, rules string
		file        string
		odd         func(name string) error
		notes       []string
		errors      []string
		markdown    []string
	}{
		{"all readable", "", "", nil, nil, nil, nil},
		{"Starlark link to a directory", "", "fixtures/a/dir.bzl", link("."), nil, nil, nil},
		{"TOML link to a directory", "", "dir.toml", link("fixtures"), nil, nil, nil},
		{"Rust link to a directory", "", "lib.rs", link("fixtures"), nil, nil, nil},
		{"Markdown link to itself", "", "loop.md", link("loop.md"), nil, nil, []string{"loop.md"}},
		{"Rust link to itself", "", "lib.rs", link("lib.rs"), nil, nil, nil},
		{"BUILD link to a directory", "", "fixtures/BUILD", link("a"), nil, nil, nil},
		{"BUILD link to itself", "", "fixtures/BUILD", link("BUILD"), []string{"rust: skipped fixtures/BUILD: "}, nil, nil},
		{"folder no rule lists", "", "data", lock, unlessRoot("rust: skipped data: "), nil, nil},
		{"folder a rule lists", listing, "data", lock, unlessRoot("rust: skipped data: "), unlessRoot("rust: : open "), nil},
		{"folder in a fixture", "", "fixtures/a/shut", lock, unlessRoot("rust: skipped fixtures/a/shut: "), nil, nil},
		{"fixture BUILD", "", "fixtures/a/BUILD.bazel", lock, unlessRoot("rust: skipped fixtures/a/BUILD.bazel: "), unlessRoot("rust: fixtures/a: read BUILD.bazel: "), nil},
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
			args.Config.Exts = map[string]any{languageName: &rustConfig{corpus: true}}
			l := &rustLang{}
			listed := map[string][]string{}
			notes := stderrOf(t, func() {
				for _, r := range fixture.GenerateAndFinish(l, args).Gen {
					listed[r.Name()] = append(r.AttrStrings("starlark_srcs"), r.AttrStrings("markdown_srcs")...)
				}
			})
			errors := fixture.Refusals(t, l)
			for _, check := range []struct{ got, want []string }{{notes, tc.notes}, {errors, tc.errors}} {
				if !slices.EqualFunc(check.got, check.want, strings.HasPrefix) {
					t.Errorf("messages = %q, want %q", check.got, check.want)
				}
			}
			want := map[string][]string{"corpus_sources": {"//fixtures/a:BUILD.bazel", "//fixtures/a:defs.bzl", "BUILD.bazel"}}
			if tc.markdown != nil {
				want["corpus_sources"] = append(want["corpus_sources"], tc.markdown...)
			}
			if tc.errors == nil && !maps.EqualFunc(listed, want, slices.Equal) {
				t.Errorf("rules = %v, want %v", listed, want)
			}
		})
	}
}

func TestGenerateReportsASourceItCannotFollow(t *testing.T) {
	const library = "rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n)\n"
	for _, tc := range []struct {
		name, link, target, lib string
	}{
		{"dangling only source", "src/lib.rs", "gone.rs", ""},
		{"only source in an unreadable folder", "src/lib.rs", "../shut/x.rs", ""},
		{"dangling module", "src/part.rs", "gone.rs", "mod part;\n"},
		{"module in an unreadable folder", "src/part.rs", "../shut/x.rs", "mod part;\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"pkg/BUILD.bazel": library, "pkg/shut/x.rs": "pub fn x() {}\n", "pkg/src/x.txt": ""}
			if tc.lib != "" {
				files["pkg/src/lib.rs"] = tc.lib
			}
			args := fixture.Args(t, "pkg", files, []string{"BUILD.bazel"})
			args.Subdirs = []string{"shut", "src"}
			if err := os.Symlink(tc.target, filepath.Join(args.Dir, tc.link)); err != nil {
				t.Fatal(err)
			}
			shut := filepath.Join(args.Dir, "shut")
			if err := os.Chmod(shut, 0); err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() {
				if chmodErr := os.Chmod(shut, 0o755); chmodErr != nil {
					t.Error(chmodErr)
				}
			})
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), "pkg", []byte(library))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			l := &rustLang{}
			var result language.GenerateResult
			stderrOf(t, func() { result = l.GenerateRules(args) })
			if _, statErr := os.Stat(filepath.Join(args.Dir, tc.link)); statErr == nil {
				if len(l.errors) != 0 || len(result.Gen) == 0 {
					t.Errorf("errors = %v, rules = %v, want a rule and no errors", l.errors, result.Gen)
				}
				return
			}
			if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "pkg/"+tc.link) || strings.Contains(l.errors[0].Message, "orphan module") {
				t.Errorf("errors = %v, want one read error that names pkg/%s", l.errors, tc.link)
			}
			if len(result.Empty) != 0 {
				t.Errorf("removed %d rules, want none", len(result.Empty))
			}
		})
	}
}
