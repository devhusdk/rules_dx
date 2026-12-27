//go:build !windows

package rust

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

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
