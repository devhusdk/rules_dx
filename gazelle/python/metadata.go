package python

import (
	"maps"
	"path"
	"path/filepath"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/pelletier/go-toml/v2"
)

const (
	metadataName   = "project_metadata"
	metadataKind   = "python_metadata"
	metadataExt    = "python_metadata"
	unknownVersion = "0.0.0"
)

type metadataState struct {
	rel          string
	distribution string
	version      string
	entryPoints  map[string][]string
	scripts      map[string]string
}

type pyproject struct {
	Project *struct {
		Name        string                       `toml:"name"`
		Version     string                       `toml:"version"`
		Scripts     map[string]string            `toml:"scripts"`
		GUIScripts  map[string]string            `toml:"gui-scripts"`
		EntryPoints map[string]map[string]string `toml:"entry-points"`
	} `toml:"project"`
	BuildSystem *struct {
		Backend string `toml:"build-backend"`
	} `toml:"build-system"`
	Tool struct {
		Maturin maturinSettings `toml:"maturin"`
		UV      struct {
			Package *bool `toml:"package"`
		} `toml:"uv"`
	} `toml:"tool"`
}

func (p pyproject) installed() bool {
	if p.Tool.UV.Package != nil {
		return *p.Tool.UV.Package
	}
	return p.BuildSystem != nil
}

func configureMetadata(c *config.Config, rel string, rep common.Reporter) {
	file := path.Join(rel, "pyproject.toml")
	if !common.IsFile(c, file) {
		return
	}
	var parsed pyproject
	content, err := common.ReadSource(filepath.Join(c.RepoRoot, file))
	if err == nil {
		err = toml.Unmarshal(content, &parsed)
	}
	if err != nil {
		rep.Fail(common.InPackage(rel), "python: %s: read project metadata: %v", file, err)
		return
	}
	if parsed.BuildSystem != nil {
		configureMaturin(c, rel, parsed, rep)
	}
	if parsed.Project == nil {
		return
	}
	state := &metadataState{}
	if project := parsed.Project; parsed.installed() && project.Name != "" {
		state = &metadataState{rel: rel, distribution: project.Name, version: project.Version, entryPoints: map[string][]string{}}
		if state.version == "" {
			state.version = unknownVersion
		}
		groups := map[string]map[string]string{"console_scripts": project.Scripts, "gui_scripts": project.GUIScripts}
		maps.Copy(groups, project.EntryPoints)
		state.scripts = map[string]string{}
		maps.Copy(state.scripts, groups["console_scripts"])
		maps.Copy(state.scripts, groups["gui_scripts"])
		for group, entries := range groups {
			for _, name := range slices.Sorted(maps.Keys(entries)) {
				state.entryPoints[group] = append(state.entryPoints[group], name+" = "+entries[name])
			}
		}
	}
	c.Exts[metadataExt] = state
}

func metadataAt(c *config.Config) *metadataState {
	if state := common.As[*metadataState](c.Exts[metadataExt]); state != nil {
		return state
	}
	return &metadataState{}
}

func (s *metadataState) bindsIn(rel string) bool { return s.distribution != "" && s.rel == rel }

func (s *metadataState) deps(rel string, deps []string) []string {
	switch {
	case s.distribution == "":
		return deps
	case s.rel == rel:
		return append(slices.Clone(deps), ":"+metadataName)
	}
	return append(slices.Clone(deps), "//"+s.rel+":"+metadataName)
}

func metadataRule(state *metadataState) *rule.Rule {
	r := rule.NewRule(metadataKind, metadataName)
	r.SetAttr("distribution", state.distribution)
	r.SetAttr("version", state.version)
	if len(state.entryPoints) > 0 {
		r.SetAttr("entry_points", state.entryPoints)
	}
	r.SetAttr("visibility", []string{"//" + state.rel + ":__subpackages__"})
	return r
}
