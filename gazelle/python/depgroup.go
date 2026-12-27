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
	needsGroup   = "dx_python_needs_group"
)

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
}
