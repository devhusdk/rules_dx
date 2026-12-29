package python

import (
	"cmp"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	depGroupAttr = "dep_group"
	needsGroup   = "dx_python_needs_group"
)

func takesDepGroup(r *rule.Rule) bool {
	switch r.Kind() {
	case libraryKind, testKind, benchKind, binaryKind:
		return true
	case extensionKind:
		return r.Attr("library") != nil
	}
	return false
}

func needDepGroup(args language.GenerateArgs, r *rule.Rule) {
	r.SetPrivateAttr(needsGroup, true)
	old := common.ExistingRule(args.File, r.Kind(), r.Name())
	if old == nil || old.Attr(depGroupAttr) == nil {
		return
	}
	if group := old.AttrString(depGroupAttr); group != "" && !common.KeptAttr(old, depGroupAttr) && common.GonePythonDepGroup(args.Config, group) {
		old.DelAttr(depGroupAttr)
		r.DelAttr(depGroupAttr)
		return
	}
	r.SetAttr(depGroupAttr, old.Attr(depGroupAttr))
}

func setDepGroup(c *config.Config, r *rule.Rule, from label.Label) {
	if r.PrivateAttr(needsGroup) == nil {
		return
	}
	written := r.AttrString(depGroupAttr)
	if written == "" && r.Attr(depGroupAttr) != nil {
		return
	}
	packages, settled := common.ReachedPackages(c, from, []string{libraryKind, clientKind, "filegroup"})
	if !settled {
		return
	}
	find, notice := common.PythonDepGroup, common.NoticeDepGroup
	if r.Kind() == libraryKind {
		find, notice = common.PythonLibraryDepGroup, common.NoticeLibraryDepGroup
	}
	group, problem := find(c, from.Pkg, written, packages)
	if problem != "" {
		notice(c, r, from, problem)
	}
	if group != "" {
		r.SetAttr(depGroupAttr, group)
	}
	if r.Kind() == testKind {
		addGroupPlugins(c, r, from, cmp.Or(written, group))
	}
}

// Why: pytest loads every installed plugin, and a test uses one through a fixture, a marker or a setting, so no import names it.
func addGroupPlugins(c *config.Config, r *rule.Rule, from label.Label, group string) {
	deps := r.AttrStrings("deps")
	var plugins []string
	for _, written := range deps {
		pytest, err := label.Parse(written)
		if err != nil || pytest.Pkg != pytestImport {
			continue
		}
		for _, name := range common.PythonGroupPackages(c, pytest.Repo, group, pytestImport+"-") {
			found, _ := common.ExternalLabels(c, languageName, name)
			for _, plugin := range found {
				if plugin.Repo == pytest.Repo {
					plugins = append(plugins, plugin.Rel(from.Repo, from.Pkg).String())
				}
			}
		}
	}
	if len(plugins) > 0 {
		r.SetAttr("deps", common.UnionLabels(from, deps, plugins))
	}
}
