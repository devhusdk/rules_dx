package python

import (
	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	depGroupAttr = "dep_group"
	importerKey  = "dx_python_importer"
)

func needDepGroup(args language.GenerateArgs, r, importer *rule.Rule) {
	r.SetPrivateAttr(importerKey, importer)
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
	importer, ok := r.PrivateAttr(importerKey).(*rule.Rule)
	if !ok {
		return
	}
	written := r.AttrString(depGroupAttr)
	if written == "" && r.Attr(depGroupAttr) != nil {
		return
	}
	var deps []label.Label
	for _, dep := range common.ListedStrings(importer.Attr("deps")) {
		deps = append(deps, common.CanonicalLabel(from, dep))
	}
	find, notice := common.PythonDepGroup, common.NoticeDepGroup
	if r.Kind() == libraryKind {
		find, notice = common.PythonLibraryDepGroup, common.NoticeLibraryDepGroup
	}
	group, problem := find(c, from.Pkg, written, deps)
	if problem != "" {
		notice(c, r, from, problem)
	}
	if group != "" {
		r.SetAttr(depGroupAttr, group)
	}
}
