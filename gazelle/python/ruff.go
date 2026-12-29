package python

import (
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var uvManifestFile = common.ManifestName("uv")

var ruffFiles = []string{".ruff.toml", "ruff.toml"}

const (
	ruffKind   = common.ToolConfigKind
	ruffTool   = "ruff"
	ruffName   = "ruff_config"
	ruffExt    = "python_ruff"
	nativeDefs = "core:defs.bzl"
)

type ruffState struct {
	rel   string
	file  string
	stale []string
}

func ruffLabel(rel string) string { return "//" + rel + ":" + ruffName }

func generatedRuffRule(r *rule.Rule) bool {
	src := r.AttrString("src")
	return r.Name() == ruffName && r.AttrString("tool") == ruffTool && (src == uvManifestFile || slices.Contains(ruffFiles, src))
}

func configureRuff(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	defer common.UnmapKinds(c, f, pythonKinds)()
	state := *ruffAt(c)
	binds, err := common.BindsRootConfigs(c)
	if err != nil && rel == "" {
		common.FailRead(rep.Fail, "python", rel, common.FamiliesFile, err)
	}
	if !binds {
		for _, name := range ruffFiles {
			if common.Exists(c, path.Join(rel, name)) {
				state.rel, state.file = rel, name
				break
			}
		}
	}
	if old := common.ExistingRule(f, ruffKind, ruffName); old != nil && generatedRuffRule(old) && !state.bindsIn(rel) {
		state.stale = append(slices.Clone(state.stale), ruffLabel(rel))
	}
	c.Exts[ruffExt] = &state
}

func ruffAt(c *config.Config) *ruffState {
	if c == nil {
		return &ruffState{}
	}
	if state := common.As[*ruffState](c.Exts[ruffExt]); state != nil {
		return state
	}
	return &ruffState{}
}

func (s *ruffState) bindsIn(rel string) bool { return s.file != "" && s.rel == rel }

func ruffRule(state *ruffState) *rule.Rule {
	r := rule.NewRule(ruffKind, ruffName)
	r.SetAttr("src", state.file)
	r.SetAttr("tool", ruffTool)
	r.SetAttr("visibility", []string{"//" + state.rel + ":__subpackages__"})
	return r
}

func withRuffHint(existing *rule.Rule, state *ruffState, rel string) []string {
	absolute := func(hint string) string {
		if hint == ":"+ruffName {
			return ruffLabel(rel)
		}
		return hint
	}
	var hints []string
	if existing != nil {
		hints = slices.DeleteFunc(existing.AttrStrings("aspect_hints"), func(hint string) bool {
			return slices.Contains(state.stale, absolute(hint))
		})
	}
	bound := ruffLabel(state.rel)
	if state.file == "" || slices.ContainsFunc(hints, func(hint string) bool { return absolute(hint) == bound }) {
		return hints
	}
	if state.rel == rel {
		return append(hints, ":"+ruffName)
	}
	return append(hints, bound)
}
