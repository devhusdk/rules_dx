package common

import (
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/rule"
)

func TestWrittenServersTakeEveryLabelOfTheSamePackage(t *testing.T) {
	for _, ref := range []string{":web", "//pkg:web", "web"} {
		file := rule.EmptyFile("pkg/BUILD.bazel", "pkg")
		server := rule.NewRule("app_binary", serverName)
		server.SetAttr("app", ref)
		server.Insert(file)
		var apps []string
		WrittenServers(file, "app_binary", func(_, app string, r *rule.Rule) *rule.Rule {
			apps = append(apps, app)
			return r
		})
		if !slices.Equal(apps, []string{"web"}) {
			t.Errorf("apps of %q = %v, want web", ref, apps)
		}
	}
}
