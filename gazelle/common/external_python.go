package common

import (
	"regexp"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/pelletier/go-toml/v2"
)

var pyNameRun = regexp.MustCompile(`[-_.]+`)

func pythonNormalize(name string) string {
	return strings.ToLower(pyNameRun.ReplaceAllString(name, "-"))
}

func pythonHubName(name string) string {
	return strings.ToLower(pyNameRun.ReplaceAllString(name, "_"))
}

type uvLock struct {
	Manifest struct {
		Members []string `toml:"members"`
	} `toml:"manifest"`
	Conflicts [][]struct {
		Package string `toml:"package"`
		Extra   string `toml:"extra"`
		Group   string `toml:"group"`
	} `toml:"conflicts"`
	Package []uvPackage `toml:"package"`
}

type uvPackage struct {
	Name         string                    `toml:"name"`
	Source       map[string]any            `toml:"source"`
	Dependencies []uvDependency            `toml:"dependencies"`
	Optional     map[string][]uvDependency `toml:"optional-dependencies"`
}

type uvDependency struct {
	Name  string   `toml:"name"`
	Extra []string `toml:"extra"`
}

func (p uvPackage) local() bool {
	for _, kind := range []string{"virtual", "editable", "directory"} {
		if _, ok := p.Source[kind]; ok {
			return true
		}
	}
	return false
}

type pythonRequirement struct{ name, extra string }

func requirementsOf(name string, extras []string) []pythonRequirement {
	needs := []pythonRequirement{{name: pythonNormalize(name)}}
	for _, extra := range extras {
		needs = append(needs, pythonRequirement{pythonNormalize(name), pythonNormalize(extra)})
	}
	return needs
}

type pythonManifest struct {
	names     map[string]bool
	members   []string
	requires  map[pythonRequirement][]pythonRequirement
	conflicts map[pythonRequirement]bool
}

func parseUVLockManifest(content []byte, _ string) (externalManifest, error) {
	var lock uvLock
	if err := toml.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	m := &pythonManifest{names: map[string]bool{}, members: lock.Manifest.Members, requires: map[pythonRequirement][]pythonRequirement{}, conflicts: map[pythonRequirement]bool{}}
	for _, set := range lock.Conflicts {
		for _, item := range set {
			if item.Group == "" {
				m.conflicts[pythonRequirement{pythonNormalize(item.Package), pythonNormalize(item.Extra)}] = true
			}
		}
	}
	for _, pkg := range lock.Package {
		name := pythonNormalize(pkg.Name)
		if name != "" && !pkg.local() {
			m.names[name] = true
		}
		add := func(extra string, deps []uvDependency) {
			from := pythonRequirement{name, pythonNormalize(extra)}
			for _, dep := range deps {
				m.requires[from] = append(m.requires[from], requirementsOf(dep.Name, dep.Extra)...)
			}
		}
		add("", pkg.Dependencies)
		for extra, deps := range pkg.Optional {
			add(extra, deps)
		}
	}
	return m, nil
}

func (m *pythonManifest) memberRequirements(projects []string) []pythonRequirement {
	own := map[string]bool{}
	for _, project := range projects {
		own[pythonNormalize(project)] = true
	}
	var needs []pythonRequirement
	for from, deps := range m.requires {
		if !own[from.name] || m.conflicts[from] {
			continue
		}
		for _, dep := range deps {
			if !own[dep.name] {
				needs = append(needs, dep)
			}
		}
	}
	return needs
}

func (m *pythonManifest) reached(open []pythonRequirement) map[string]bool {
	seen, packages := map[pythonRequirement]bool{}, map[string]bool{}
	for len(open) > 0 {
		next := open[len(open)-1]
		open = open[:len(open)-1]
		if seen[next] {
			continue
		}
		seen[next] = true
		if m.names[next.name] {
			packages[next.name] = true
		}
		open = append(open, m.requires[next]...)
	}
	return packages
}

func (m *pythonManifest) Lookup(repo, name string) ([]label.Label, string) {
	top, _, _ := strings.Cut(name, ".")
	dist := pythonNormalize(top)
	if !m.names[dist] {
		return nil, registryEntry("uv").notProvided(top)
	}
	hub := pythonHubName(top)
	return []label.Label{{Repo: repo, Pkg: hub, Name: hub}}, ""
}
