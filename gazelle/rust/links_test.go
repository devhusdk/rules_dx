package rust

import (
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
)

func TestGenerateStopsForAListedLinkToADirectory(t *testing.T) {
	const (
		library  = "rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n    visibility = [\"//visibility:public\"],\n)\n"
		smoke    = "rust_test(\n    name = \"smoke\",\n    srcs = [\"tests/smoke.rs\"],\n    crate_root = \"tests/smoke.rs\",\n    deps = [\"//hand:x\"],\n)\n"
		markdown = "# gazelle:dx_rust_corpus true\nreal_source_target(\n    name = \"corpus_markdown\",\n    markdown_srcs = [\"a.md\"],\n    tags = [\"corpus\", \"hand\"],\n)\n"
		fixtures = "real_source_target(\n    name = \"fixtures\",\n    markdown_srcs = [\"a.md\"],\n)\n"
		data     = "filegroup(\n    name = \"docs\",\n    srcs = [\"a.md\"],\n)\n"
		manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"
	)
	for _, tc := range []struct {
		name, build, cargo, link string
		want                     []string
	}{
		{"library", library, "", "src/lib.rs", []string{"rust: pkg: open "}},
		{"library with Cargo", library, manifest, "src/lib.rs", []string{"rust: pkg: open "}},
		{"integration test", smoke, "", "tests/smoke.rs", []string{"rust: pkg: open "}},
		{"integration test with Cargo", smoke, manifest, "tests/smoke.rs", []string{"rust: pkg: open "}},
		{"own label", strings.ReplaceAll(library, `"src/lib.rs"`, `"//pkg:src/lib.rs"`), "", "src/lib.rs", []string{"rust: pkg: open "}},
		{"source no rule lists", library, "", "src/other.rs", nil},
		{"corpus file", markdown, "", "a.md", []string{"rust: pkg: read a.md: open "}},
		{"corpus file no rule lists", markdown, "", "b.md", nil},
		{"corpus file of a fixture", fixtures, "", "a.md", nil},
		{"corpus file another kind lists", data, "", "a.md", nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"pkg/BUILD.bazel": tc.build, "pkg/target/a.txt": "", "pkg/src/a.txt": "", "pkg/tests/a.txt": ""}
			if tc.cargo != "" {
				files["pkg/Cargo.toml"] = tc.cargo
			}
			for name, content := range map[string]string{"src/lib.rs": "pub fn x() {}\n", "a.md": "", "tests/smoke.rs": "#[test]\nfn x() {}\n"} {
				if name != tc.link && strings.Contains(tc.build, name) {
					files["pkg/"+name] = content
				}
			}
			args := fixture.Args(t, "pkg", files, nil)
			for name := range files {
				if local := strings.TrimPrefix(name, "pkg/"); !strings.Contains(local, "/") {
					args.RegularFiles = append(args.RegularFiles, local)
				}
			}
			args.Subdirs = []string{"src", "target", "tests"}
			linktest.Link(t, strings.Repeat("../", strings.Count(tc.link, "/"))+"target", filepath.Join(args.Dir, tc.link))
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), "pkg", []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			args.Config.Exts = map[string]interface{}{languageName: &rustConfig{corpus: true}}
			l := &rustLang{}
			result := l.GenerateRules(args)
			var got []string
			for _, e := range l.errors {
				got = append(got, e.Message)
			}
			if !slices.EqualFunc(got, tc.want, func(message, prefix string) bool {
				return strings.HasPrefix(message, prefix) && strings.HasSuffix(message, "not a regular file")
			}) {
				t.Errorf("errors = %q, want %q", got, tc.want)
			}
			if len(got) == 0 && len(result.Empty) != 0 {
				t.Errorf("removed %d rules, want none", len(result.Empty))
			}
		})
	}
}
