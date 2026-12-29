package common

import (
	"cmp"
	_ "embed"
	"encoding/json"
	"fmt"
	"maps"
	"path"
	"regexp"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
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
	if e.Ecosystem == "maven" {
		return fmt.Sprintf("for a package from %s, list it there and run dx generate --apply, which writes %s and declares it in MODULE.bazel", e.Manifest, file)
	}
	var steps string
	if file != e.Manifest {
		steps = "for a package from " + e.Manifest + ", "
	}
	if e.Resolver == "" {
		steps += "create " + file + ", "
	}
	return fmt.Sprintf("%sdeclare %s in MODULE.bazel with a %s tag of %s, and run dx generate --apply", steps, file, e.Tag, e.Extension)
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

func (e lockRegistryEntry) notProvided(name string) string {
	where := e.Manifest
	if e.Ecosystem == "cabal" {
		where = "build-depends in a .cabal file"
	}
	return fmt.Sprintf("no package in %s provides %s; add it to %s", e.Lock, name, where)
}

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
		parser := externalParser{
			Discover:    e.Lock,
			DefaultRepo: e.Hub,
			HubPerSet:   true,
			Tag:         &lockTag{Ecosystem: e.Ecosystem, Hub: "name", Lock: "lock"},
			Parse:       parseLockManifest(e),
		}
		if e.Ecosystem == "nuget" {
			parser.Catalog, parser.Listed = e.Manifest, listNuGetPackages
		}
		externalParsers[e.Ecosystem] = parser
	}
}

type lockManifest struct {
	entry     lockRegistryEntry
	provides  map[string][]string
	functions map[string][]string
	named     map[string]string
	carriers  map[string][]string
	empty     map[string]bool
	products  map[string]map[string][]string
	listed    map[string]bool
}

func listNuGetPackages(manifest externalManifest, catalog []byte) (externalManifest, error) {
	var props struct {
		Groups []struct {
			Versions []projectInclude `xml:"PackageVersion"`
			Global   []projectInclude `xml:"GlobalPackageReference"`
		} `xml:"ItemGroup"`
	}
	if err := NewXMLDecoder(catalog).Decode(&props); err != nil {
		return nil, err
	}
	listed := *MustAs[*lockManifest](manifest)
	listed.listed = map[string]bool{}
	for _, group := range props.Groups {
		for _, include := range slices.Concat(group.Versions, group.Global) {
			listed.listed[listed.key(include.Include)] = true
		}
	}
	return &listed, nil
}

func parseLockManifest(entry lockRegistryEntry) func([]byte, string) (externalManifest, error) {
	return func(content []byte, path string) (externalManifest, error) {
		var lock struct {
			Ecosystem string `json:"ecosystem"`
			Packages  []struct {
				Name     string   `json:"name"`
				Provides []string `json:"provides"`
				Deps     []string `json:"deps"`
				Extra    struct {
					ComposerFunctions []string            `json:"composer_functions"`
					SwiftProducts     map[string][]string `json:"swift_products"`
					SwiftTargets      map[string]struct {
						Module string `json:"module"`
					} `json:"swift_targets"`
				} `json:"extra"`
			} `json:"packages"`
		}
		if err := json.Unmarshal(content, &lock); err != nil {
			return nil, err
		}
		if lock.Ecosystem != entry.Ecosystem {
			return nil, fmt.Errorf("%s is a lock of ecosystem %q, not %q", path, lock.Ecosystem, entry.Ecosystem)
		}
		m := &lockManifest{entry: entry, provides: map[string][]string{}, functions: map[string][]string{}, named: map[string]string{}, empty: map[string]bool{}, products: map[string]map[string][]string{}}
		for _, p := range lock.Packages {
			pkg := m.key(p.Name)
			m.empty[pkg] = len(p.Provides) == 0
			if products := p.Extra.SwiftProducts; len(products) > 1 {
				byModule := map[string][]string{}
				for product, targets := range products {
					for _, target := range targets {
						module := p.Extra.SwiftTargets[target].Module
						byModule[module] = append(byModule[module], product)
					}
				}
				for module, names := range byModule {
					slices.SortFunc(names, func(a, b string) int {
						return cmp.Or(compareBool(b == module, a == module), cmp.Compare(len(products[a]), len(products[b])), cmp.Compare(a, b))
					})
				}
				m.products[pkg] = byModule
			}
			for _, function := range p.Extra.ComposerFunctions {
				m.functions[function] = append(m.functions[function], pkg)
			}
			for _, imp := range p.Provides {
				imp = m.key(imp)
				if !slices.Contains(m.provides[imp], pkg) {
					m.provides[imp] = append(m.provides[imp], pkg)
				}
			}
		}
		if m.ignoresCase() {
			deps := map[string][]string{}
			for _, p := range lock.Packages {
				deps[m.key(p.Name)] = p.Deps
			}
			m.carriers = m.carried(deps)
			for _, p := range lock.Packages {
				m.named[m.key(p.Name)] = m.key(p.Name)
			}
			for _, p := range lock.Packages {
				pkg := m.key(p.Name)
				namespace := majorVersionSuffix.ReplaceAllString(pkg, "")
				if _, taken := m.named[namespace]; !taken {
					m.named[namespace] = pkg
				}
			}
		}
		return m, nil
	}
}

func compareBool(a, b bool) int {
	switch {
	case a == b:
		return 0
	case a:
		return 1
	}
	return -1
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
	if pkgs := m.functions[name]; len(pkgs) > 0 {
		return m.labels(repo, name, pkgs), ""
	}
	if pkgs := m.find(m.key(name)); len(pkgs) > 0 {
		return m.labels(repo, name, pkgs), ""
	}
	if m.ignoresCase() && IsFSharpCorePlatform(name) && m.named[fsharpCore] != "" {
		return m.Lookup(repo, fsharpCore)
	}
	return nil, m.entry.notProvided(name)
}

func (m *lockManifest) Providers(repo, name string) []label.Label {
	if !m.ignoresCase() {
		return nil
	}
	return m.labels(repo, name, slices.Concat(m.provides[m.key(name)], m.carriers[m.key(name)]))
}

func (m *lockManifest) carried(deps map[string][]string) map[string][]string {
	provided := map[string][]string{}
	for imp, pkgs := range m.provides {
		for _, pkg := range pkgs {
			provided[pkg] = append(provided[pkg], imp)
		}
	}
	carried := map[string][]string{}
	for _, pkg := range slices.Sorted(maps.Keys(deps)) {
		if !m.empty[pkg] {
			continue
		}
		seen := map[string]bool{pkg: true}
		queue := slices.Clone(deps[pkg])
		for len(queue) > 0 {
			dep := m.key(queue[0])
			queue = queue[1:]
			if seen[dep] {
				continue
			}
			seen[dep] = true
			for _, imp := range provided[dep] {
				if !slices.Contains(carried[imp], pkg) {
					carried[imp] = append(carried[imp], pkg)
				}
			}
			queue = append(queue, deps[dep]...)
		}
	}
	return carried
}

func (m *lockManifest) Covering(repo, name string) []label.Label {
	var covering []label.Label
	for _, pkg := range m.find(m.key(name)) {
		for _, product := range m.products[pkg][name] {
			covering = append(covering, label.New(repo, pkg, product))
		}
	}
	return covering
}

func (m *lockManifest) find(name string) []string {
	if pkg, ok := m.named[name]; ok {
		return []string{pkg}
	}
	var above []string
	if i := strings.LastIndexAny(name, m.separators()); i >= 0 && !m.flatHub() {
		above = m.find(name[:i])
	}
	pkgs, ok := m.provides[name]
	if !ok {
		return above
	}
	if !m.ignoresCase() {
		return pkgs
	}
	if len(above) == 1 && (m.empty[above[0]] || slices.Contains(pkgs, above[0])) {
		return above
	}
	below := slices.DeleteFunc(slices.Clone(pkgs), func(pkg string) bool { return !strings.HasPrefix(pkg, name+".") })
	if len(below) == 1 {
		return below
	}
	named := slices.DeleteFunc(slices.Clone(pkgs), func(pkg string) bool { return !m.listed[pkg] })
	if len(named) == 1 {
		return named
	}
	return pkgs
}

func (m *lockManifest) labels(repo, name string, pkgs []string) []label.Label {
	labels := make([]label.Label, 0, len(pkgs))
	for _, pkg := range pkgs {
		if products := m.products[pkg][name]; len(products) > 0 {
			labels = append(labels, label.New(repo, pkg, products[0]))
			continue
		}
		labels = append(labels, m.label(repo, pkg))
	}
	return labels
}

func (m *lockManifest) label(repo, pkg string) label.Label {
	if m.flatHub() {
		return label.New(repo, "", path.Base(pkg))
	}
	return label.New(repo, pkg, path.Base(pkg))
}

func (m *lockManifest) flatHub() bool {
	return m.entry.Ecosystem == "cabal" || m.entry.Ecosystem == "terraform"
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
