//go:build !windows

package common

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/rule"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

func TestMacroLoadsThatCannotBeChecked(t *testing.T) {
	macro := config.MappedKind{FromKind: dotKind, KindName: "lax", KindLoad: "//old:defs.bzl"}
	for _, tc := range []struct {
		name    string
		kinds   map[string]config.MappedKind
		content string
		want    string
	}{
		{"a file that links to itself", map[string]config.MappedKind{dotKind: macro}, "", "dx cannot read old/defs.bzl: "},
		{"a loop of mappings", map[string]config.MappedKind{dotKind: macro, "lax": {FromKind: "lax", KindName: dotKind, KindLoad: "//old:defs.bzl"}}, "", "kind map loop"},
		{"a BUILD file that does not parse", map[string]config.MappedKind{dotKind: macro}, "load(", "syntax error"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			c := manifestConfig()
			c.RepoRoot, c.KindMap = t.TempDir(), tc.kinds
			c.Exts = map[string]any{mappedMacrosKey: []mappedMacro{{dotKind, macro.KindName, macro.KindLoad}}}
			treetest.Write(t, c.RepoRoot, map[string]string{"old/BUILD.bazel": ""})
			if err := os.Symlink("defs.bzl", filepath.Join(c.RepoRoot, "old", "defs.bzl")); err != nil {
				t.Fatal(err)
			}
			created := rule.NewRule("lax", "own")
			packages := ManifestRecorder{Visited: []PackageRecord{{Rel: "n", Dir: filepath.Join(c.RepoRoot, "n"), Cfg: c, Content: []byte(tc.content), Gen: []*rule.Rule{created}, GenKinds: []string{dotKind}}}}
			var failures []string
			packages.CheckMacroLoads("dispatch", func(_ PackageRef, format string, args ...any) {
				failures = append(failures, fmt.Sprintf(format, args...))
			})
			if len(failures) != 1 || !strings.Contains(failures[0], tc.want) {
				t.Errorf("failures = %q, want one with %q", failures, tc.want)
			}
		})
	}
}
