package python

import (
	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

// Why: no import names a stub distribution, and a type checker reads the types of a package from it. A dependency group with the package and without the stubs would stop building.
func addStubDistributions(c *config.Config, r *rule.Rule, from label.Label) {
	deps := r.AttrStrings("deps")
	var stubs []string
	for _, written := range deps {
		dep, err := label.Parse(written)
		if err != nil || dep.Repo == "" {
			continue
		}
		for _, name := range []string{dep.Pkg + "-stubs", "types-" + dep.Pkg} {
			for _, found := range common.ExternalLabelsBeside(c, languageName, dep.Repo, dep.Pkg, name) {
				if common.PythonGroupsKeepTogether(c, dep.Repo, dep.Pkg, name) {
					stubs = append(stubs, found.String())
				}
			}
		}
	}
	if len(stubs) > 0 {
		r.SetAttr("deps", common.UnionLabels(from, deps, stubs))
	}
}
