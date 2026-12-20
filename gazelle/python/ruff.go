package python

import (
	"os"
	"path"
	"path/filepath"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/pelletier/go-toml/v2"
)

var uvManifestFile = common.ManifestName("uv")

const (
	ruffKind   = common.ToolConfigKind
	ruffTool   = "ruff"
	ruffName   = "ruff_config"
	ruffExt    = "python_ruff"
	nativeDefs = "core:defs.bzl"
)

type ruffState struct {
	rel       string
	file      string
	initOwned bool
}

func (s *ruffState) label() string { return "//" + s.rel + ":" + ruffName }

func ruffFile(c *config.Config, rel string) string {
	for _, name := range []string{".ruff.toml", "ruff.toml"} {
		if common.Exists(c, path.Join(rel, name)) {
			return name
		}
	}
	manifest := path.Join(rel, uvManifestFile)
	if !common.IsFile(c, manifest) {
		return ""
	}
	content, err := os.ReadFile(filepath.Join(c.RepoRoot, filepath.FromSlash(manifest)))
	if err != nil {
		return ""
	}
	var raw struct {
		Tool map[string]any `toml:"tool"`
	}
	if toml.Unmarshal(common.StripBOM(content), &raw) != nil {
		return ""
	}
	if _, ok := raw.Tool["ruff"]; ok {
		return uvManifestFile
	}
	return ""
}

func configureRuff(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	common.ConfigureOwnedConfigs(c, rel)
	if file := ruffFile(c, rel); file != "" {
		state := &ruffState{rel: rel, file: file}
		state.initOwned = rel == "" && common.OwnsRootConfig(c, ruffTool, file)
		c.Exts[ruffExt] = state
	}
}

func ruffAt(c *config.Config) *ruffState {
	if c == nil {
		return nil
	}
	state, _ := c.Exts[ruffExt].(*ruffState)
	return state
}

func ruffRule(state *ruffState, rel string) *rule.Rule {
	r := rule.NewRule(ruffKind, ruffName)
	r.SetAttr("src", state.file)
	r.SetAttr("tool", ruffTool)
	r.SetAttr("visibility", []string{"//" + rel + ":__subpackages__"})
	return r
}

func withRuffHint(c *config.Config, existing *rule.Rule, state *ruffState, rel string) []string {
	var hints []string
	if existing != nil {
		hints = existing.AttrStrings("aspect_hints")
	}
	if state == nil {
		return hints
	}
	if state.initOwned {
		var kept []string
		for _, hint := range hints {
			if hint != state.label() && !(rel == "" && hint == ":"+ruffName) {
				kept = append(kept, hint)
			}
		}
		return kept
	}
	label := state.label()
	if state.rel == rel {
		label = ":" + ruffName
	}
	for _, hint := range hints {
		if hint == label || hint == state.label() {
			return hints
		}
	}
	return append(hints, label)
}

func existingRule(file *rule.File, kind, name string) *rule.Rule {
	if file == nil {
		return nil
	}
	for _, r := range file.Rules {
		if r.Name() == name && r.Kind() == kind {
			return r
		}
	}
	return nil
}
