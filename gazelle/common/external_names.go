package common

import (
	"encoding/json"
	"fmt"
	"regexp"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

type namedLockManifest struct {
	entry       lockRegistryEntry
	packages    map[string]bool
	candidates  func(name string) []string
	perPackage  bool
	groupSuffix map[string]string
}

func (m *namedLockManifest) Lookup(repo, name string) ([]label.Label, string) {
	for _, pkg := range m.candidates(name) {
		if m.packages[pkg] {
			if m.perPackage {
				return []label.Label{{Repo: repo + m.groupSuffix[pkg], Pkg: pkg, Name: pkg}}, ""
			}
			return []label.Label{{Repo: repo, Name: pkg}}, ""
		}
	}
	return nil, fmt.Sprintf("no package in %s provides %s; add it to %s", m.entry.Lock, name, m.entry.Manifest)
}

var (
	upperRun   = regexp.MustCompile(`([A-Z]+)([A-Z][a-z])`)
	lowerUpper = regexp.MustCompile(`([a-z\d])([A-Z])`)
)

const (
	RebarConfig     = "rebar.config"
	ErlangAppImport = "app:"
)

func hexCandidates(name string) []string {
	if app, ok := strings.CutPrefix(name, ErlangAppImport); ok {
		return []string{app}
	}
	if name != "" && name[0] >= 'a' && name[0] <= 'z' {
		return erlangModuleCandidates(name)
	}
	parts := strings.Split(name, ".")
	var out []string
	for n := len(parts); n > 0; n-- {
		var words []string
		for _, p := range parts[:n] {
			p = upperRun.ReplaceAllString(p, "${1}_${2}")
			p = lowerUpper.ReplaceAllString(p, "${1}_${2}")
			words = append(words, strings.ToLower(p))
		}
		out = append(out, strings.Join(words, "_"))
	}
	return out
}

func erlangModuleCandidates(module string) []string {
	out := []string{module}
	for i := len(module) - 1; i > 0; i-- {
		if module[i] == '_' {
			out = append(out, module[:i])
		}
	}
	return out
}

func parseHexLockManifest(content []byte, path string) (externalManifest, error) {
	entry := registryEntry("hex")
	var lock struct {
		Ecosystem string            `json:"ecosystem"`
		Inputs    map[string]string `json:"inputs"`
		Packages  []struct {
			Name string `json:"name"`
		} `json:"packages"`
	}
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	if lock.Ecosystem != entry.Ecosystem {
		return nil, fmt.Errorf("%s is a lock of ecosystem %q, not %q", path, lock.Ecosystem, entry.Ecosystem)
	}
	if _, ok := lock.Inputs[RebarConfig]; ok {
		entry.Manifest = RebarConfig
	}
	m := &namedLockManifest{entry: entry, packages: map[string]bool{}, candidates: hexCandidates, perPackage: true}
	for _, p := range lock.Packages {
		m.packages[p.Name] = true
	}
	return m, nil
}

func parseJuliaLockManifest(content []byte, _ string) (externalManifest, error) {
	var lock map[string]json.RawMessage
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	m := &namedLockManifest{
		entry:      registryEntry("julia"),
		packages:   map[string]bool{},
		candidates: func(name string) []string { return []string{name} },
	}
	for name := range lock {
		m.packages[name] = true
	}
	return m, nil
}

func nugetCandidates(name string) []string {
	parts := strings.Split(strings.ToLower(name), ".")
	var out []string
	for n := len(parts); n > 0; n-- {
		out = append(out, strings.Join(parts[:n], "."))
	}
	return out
}

func parseNugetLockManifest(content []byte, path string) (externalManifest, error) {
	entry := registryEntry("nuget")
	var lock struct {
		Ecosystem string `json:"ecosystem"`
		Groups    map[string][]struct {
			Name string `json:"name"`
		} `json:"groups"`
	}
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	if lock.Ecosystem != entry.Ecosystem {
		return nil, fmt.Errorf("%s is a lock of ecosystem %q, not %q", path, lock.Ecosystem, entry.Ecosystem)
	}
	m := &namedLockManifest{entry: entry, packages: map[string]bool{}, candidates: nugetCandidates, perPackage: true, groupSuffix: map[string]string{}}
	groups := make([]string, 0, len(lock.Groups))
	for group := range lock.Groups {
		groups = append(groups, group)
	}
	sort.Slice(groups, func(i, j int) bool {
		if (groups[i] == "main") != (groups[j] == "main") {
			return groups[i] == "main"
		}
		return groups[i] < groups[j]
	})
	for _, group := range groups {
		for _, p := range lock.Groups[group] {
			name := strings.ToLower(p.Name)
			if m.packages[name] {
				continue
			}
			m.packages[name] = true
			if group != "main" {
				m.groupSuffix[name] = "." + group
			}
		}
	}
	return m, nil
}
