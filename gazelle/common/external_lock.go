package common

import (
	"cmp"
	_ "embed"
	"encoding/json"
	"fmt"
	"path"
	"regexp"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
)

//go:embed lock_registry.json
var lockRegistryJSON []byte

//go:embed lock_files.json
var lockFilesJSON []byte

var lockFiles = func() []string {
	var patterns []string
	if err := json.Unmarshal(lockFilesJSON, &patterns); err != nil {
		panic("lock_files.json: " + err.Error())
	}
	return patterns
}()

func IsLockFile(name string) bool {
	return slices.ContainsFunc(lockFiles, func(pattern string) bool {
		matched, err := path.Match(pattern, name)
		if err != nil {
			panic("lock_files.json: " + pattern + ": " + err.Error())
		}
		return matched
	})
}

type lockRegistryEntry struct {
	Ecosystem string `json:"ecosystem"`
	Manifest  string `json:"manifest"`
	Lock      string `json:"lock"`
	Declares  string `json:"declares"`
	Hub       string `json:"hub"`
	Imports   string `json:"imports"`
	Extension string `json:"extension"`
	Tag       string `json:"tag"`
	Resolver  string `json:"resolver"`
}

func (e lockRegistryEntry) declared() string { return cmp.Or(e.Declares, e.Lock) }

func (e lockRegistryEntry) declareLock() string {
	file := e.declared()
	var steps string
	if file != e.Manifest {
		steps = "for a package from " + e.Manifest + ", "
	}
	if e.Resolver == "" {
		steps += "create " + file + ", "
	}
	return fmt.Sprintf("%sdeclare %s in MODULE.bazel with a %s tag of %s, and run dx generate --apply", steps, file, e.Tag, e.Extension)
}

func unreadLockHint(c *config.Config, ecosystem string) string {
	entry := registryEntry(ecosystem)
	found := readHubLocks(c.RepoRoot, lockTag{Ecosystem: ecosystem, Hub: "name", Lock: "lock"})
	if len(found.problems) > 0 {
		return found.problems[0].text
	}
	if len(found.locks) > 0 {
		return fmt.Sprintf("dx does not find modules in %s yet, so a package from it needs a mapping", entry.Lock)
	}
	return entry.declareLock() + "; dx does not find modules in that lock yet, so also add a mapping"
}

var registryEntries = func() map[string]lockRegistryEntry {
	var list []lockRegistryEntry
	if err := json.Unmarshal(lockRegistryJSON, &list); err != nil {
		panic("lock_registry.json: " + err.Error())
	}
	entries := map[string]lockRegistryEntry{}
	for _, e := range list {
		entries[e.Ecosystem] = e
	}
	return entries
}()

func registryEntry(ecosystem string) lockRegistryEntry {
	e, ok := registryEntries[ecosystem]
	if !ok {
		panic("lock_registry.json: no entry for " + ecosystem)
	}
	return e
}

func ManifestName(ecosystem string) string {
	return registryEntry(ecosystem).Manifest
}

func LockName(ecosystem string) string {
	return registryEntry(ecosystem).Lock
}

func HubName(ecosystem string) string {
	return registryEntry(ecosystem).Hub
}

var lockRegistry = func() []lockRegistryEntry {
	var entries []lockRegistryEntry
	for _, e := range registryEntries {
		if _, ok := externalParsers[e.Ecosystem]; ok {
			continue
		}
		if e.Imports == "provides" {
			entries = append(entries, e)
		}
	}
	sort.Slice(entries, func(i, j int) bool { return entries[i].Ecosystem < entries[j].Ecosystem })
	return entries
}()

func init() {
	for _, e := range lockRegistry {
		externalParsers[e.Ecosystem] = externalParser{
			Discover:    e.Lock,
			DefaultRepo: e.Hub,
			HubPerSet:   true,
			Tag:         &lockTag{Ecosystem: e.Ecosystem, Hub: "name", Lock: "lock"},
			Parse:       parseLockManifest(e),
		}
	}
}

type lockManifest struct {
	entry    lockRegistryEntry
	provides map[string][]string
}

func parseLockManifest(entry lockRegistryEntry) func([]byte, string) (externalManifest, error) {
	return func(content []byte, path string) (externalManifest, error) {
		var lock struct {
			Ecosystem string `json:"ecosystem"`
			Packages  []struct {
				Name     string   `json:"name"`
				Provides []string `json:"provides"`
			} `json:"packages"`
		}
		if err := json.Unmarshal(content, &lock); err != nil {
			return nil, err
		}
		if lock.Ecosystem != entry.Ecosystem {
			return nil, fmt.Errorf("%s is a lock of ecosystem %q, not %q", path, lock.Ecosystem, entry.Ecosystem)
		}
		m := &lockManifest{entry: entry, provides: map[string][]string{}}
		for _, p := range lock.Packages {
			pkg := m.key(p.Name)
			for _, imp := range p.Provides {
				imp = m.key(imp)
				if !slices.Contains(m.provides[imp], pkg) {
					m.provides[imp] = append(m.provides[imp], pkg)
				}
			}
		}
		if m.ignoresCase() {
			for _, p := range lock.Packages {
				m.provides[m.key(p.Name)] = []string{m.key(p.Name)}
			}
			for _, p := range lock.Packages {
				pkg := m.key(p.Name)
				namespace := majorVersionSuffix.ReplaceAllString(pkg, "")
				if _, taken := m.provides[namespace]; !taken {
					m.provides[namespace] = []string{pkg}
				}
			}
		}
		return m, nil
	}
}

const fsharpCore = "fsharp.core"

var majorVersionSuffix = regexp.MustCompile(`\.v[0-9]+$`)

func writtenMajor(found label.Label, written []label.Label) []label.Label {
	family := majorVersionSuffix.ReplaceAllString(found.Pkg, "")
	if family == found.Pkg {
		return []label.Label{found}
	}
	var others []label.Label
	for _, dep := range written {
		if dep.Repo != found.Repo || !strings.HasPrefix(dep.Pkg, family+".") {
			continue
		}
		if dep.Pkg == found.Pkg || strings.HasPrefix(dep.Pkg, found.Pkg+".") {
			return []label.Label{found}
		}
		others = append(others, dep)
	}
	if len(others) == 0 {
		return []label.Label{found}
	}
	return others
}

func (m *lockManifest) Lookup(repo, name string) ([]label.Label, string) {
	candidate := m.key(name)
	for {
		if pkgs, ok := m.provides[candidate]; ok {
			labels := make([]label.Label, 0, len(pkgs))
			for _, pkg := range pkgs {
				labels = append(labels, m.label(repo, pkg))
			}
			return labels, ""
		}
		i := strings.LastIndexAny(candidate, m.separators())
		if i < 0 || m.listsModules() {
			break
		}
		candidate = candidate[:i]
	}
	if m.ignoresCase() && IsFSharpCorePlatform(name) && len(m.provides[fsharpCore]) > 0 {
		return m.Lookup(repo, fsharpCore)
	}
	return nil, fmt.Sprintf("no package in %s provides %s; add it to %s", m.entry.Lock, name, m.entry.Manifest)
}

func (m *lockManifest) label(repo, pkg string) label.Label {
	if m.listsModules() {
		return label.New(repo, "", pkg)
	}
	return label.New(repo, pkg, path.Base(pkg))
}

func (m *lockManifest) listsModules() bool {
	return m.entry.Ecosystem == "cabal"
}

func (m *lockManifest) ignoresCase() bool {
	return m.entry.Ecosystem == "nuget"
}

func (m *lockManifest) key(name string) string {
	if m.ignoresCase() {
		return strings.ToLower(name)
	}
	return name
}

func (m *lockManifest) separators() string {
	if m.entry.Ecosystem == "cpan" {
		return `/.\:`
	}
	return `/.\`
}
