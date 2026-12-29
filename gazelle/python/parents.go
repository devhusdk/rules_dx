package python

import (
	"bytes"
	"path"
	"path/filepath"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

// Why: without a parent package's __init__.py in runfiles, Bazel puts an empty one there and its code never runs; only a program or test can take the dependency without a cycle.
func addParentPackages(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) {
	deps := r.AttrStrings("deps")
	var start []label.Label
	for _, dep := range deps {
		start = append(start, common.CanonicalLabel(from, dep))
	}
	self := common.CanonicalLabel(from, ":"+r.Name())
	reached := common.ImportClosure(c, start)
	seen := map[label.Label]bool{self: true}
	for _, dep := range reached {
		seen[dep] = true
	}
	var parents []string
	for i := 0; i < len(reached); i++ {
		for dir := reached[i].Pkg; dir != "" && dir != "."; dir = path.Dir(dir) {
			parent, found := parentLibrary(c, ix, dir)
			if !found || seen[parent] {
				continue
			}
			seen[parent] = true
			parents = append(parents, parent.Rel("", from.Pkg).String())
			for _, below := range common.ImportClosure(c, []label.Label{parent}) {
				if !seen[below] || below == parent {
					seen[below] = true
					reached = append(reached, below)
				}
			}
		}
	}
	if len(parents) > 0 {
		r.SetAttr("deps", common.UnionLabels(from, deps, parents))
	}
}

func parentLibrary(c *config.Config, ix *resolve.RuleIndex, dir string) (label.Label, bool) {
	if !inPythonPackage(c, dir) {
		return label.Label{}, false
	}
	content, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), "__init__.py"))
	if err != nil {
		common.ReportUnread(languageName, dir, "__init__.py", err)
		return label.Label{}, false
	}
	if len(bytes.TrimSpace(content)) == 0 {
		return label.Label{}, false
	}
	ref := packageRef(c, dir)
	found := findModule(c, ix, ref)
	if found.Matched != ref.Spec || len(found.Matches) != 1 {
		return label.Label{}, false
	}
	return common.CanonicalLabel(label.New(c.RepoName, "", ""), found.Matches[0].Label.String()), true
}
