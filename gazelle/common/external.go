package common

import (
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

const ExternalDirective = "dx_external"

type externalParser struct {
	Discover    string
	DefaultRepo string
	HubPerSet   bool
	Tag         *lockTag
	Below       func(c *config.Config, rel string) (bool, error)
	Place       func(m externalManifest, rel string) externalManifest
	Parse       func(content []byte, path string) (externalManifest, error)
	Listed      func(m externalManifest, catalog []byte) (externalManifest, error)
	Catalog     string
	Renames     bool
}

func (p externalParser) hubAt(rel string) string {
	if !p.HubPerSet || rel == "" {
		return p.DefaultRepo
	}
	return p.DefaultRepo + "_" + strings.ReplaceAll(rel, "/", ".")
}

type externalManifest interface {
	Lookup(repo, name string) ([]label.Label, string)
}

type providersManifest interface {
	Providers(repo, name string) []label.Label
}

type objectsManifest interface {
	Objects(repo, name string) []label.Label
}

type conjoinedManifest interface {
	Conjoined(name string) bool
}

type coveringManifest interface {
	Covering(repo, name string) []label.Label
}

var externalParsers = map[string]externalParser{
	"go": {
		Discover: registryEntry("go").Manifest,
		Tag:      &lockTag{Ecosystem: "go", Upstream: []extensionFile{{"gazelle", "//:extensions.bzl"}}, Lock: "go_mod", Workspace: "go_work", Members: goWorkMembers},
		Parse:    parseGoModManifest,
	},
	"maven": {
		Discover:    registryEntry("maven").Lock,
		DefaultRepo: registryEntry("maven").Hub,
		Tag:         &lockTag{Ecosystem: "maven", Upstream: []extensionFile{{"rules_jvm_external", "//:extensions.bzl"}, {"rules_dx", "//java/private/quality:extensions.bzl"}}, Class: "install", Hub: "name", DefaultHub: registryEntry("maven").Hub, Lock: "lock_file"},
		Parse:       parseMavenManifest,
		Catalog:     registryEntry("maven").Manifest,
		Listed:      listMavenLibraries,
	},
	"python": {
		Discover:    registryEntry("uv").Lock,
		DefaultRepo: registryEntry("uv").Hub,
		Tag:         &lockTag{Ecosystem: "uv", Upstream: []extensionFile{{"rules_py", "//uv:extensions.bzl"}, {"rules_dx", "//python/private:extensions.bzl"}}, Hub: "hub_name", Lock: "lock", SharedHub: true},
		Parse:       parseUVLockManifest,
		Renames:     true,
	},
	"pub": {
		Discover:    registryEntry("pub").Lock,
		DefaultRepo: registryEntry("pub").Hub,
		Tag:         &lockTag{Ecosystem: "pub", Upstream: []extensionFile{{"rules_dart", "//dart/pub:extensions.bzl"}, {"rules_flutter", "//flutter/pub:extensions.bzl"}, {"rules_dx", "//flutter:extensions.bzl"}, {"rules_dx", "//dart/private/tools:extensions.bzl"}}, Hub: "name", Lock: "lock"},
		Parse:       parsePubLockManifest,
	},
	"julia": {
		Discover:    registryEntry("julia").Lock,
		DefaultRepo: registryEntry("julia").Hub,
		HubPerSet:   true,
		Tag:         &lockTag{Ecosystem: "julia", Upstream: []extensionFile{{"rules_julia", "//julia/pkg:extensions.bzl"}}, Hub: "name", Lock: "lockfile"},
		Parse:       parseJuliaLockManifest,
	},
	"npm": {
		Discover: registryEntry("npm").Manifest,
		Below:    npmBelow,
		Place:    placeNpmManifest,
		Parse:    parseNpmManifest,
	},
}

type externalSource struct {
	Repo     string
	Path     string
	Manifest externalManifest
	Tag      *ModuleTag
	Problem  string
	Unread   string
}

func (p externalParser) inDefaultHub(src externalSource) bool {
	return p.Tag != nil && p.Tag.DefaultHub != "" && src.Repo == p.Tag.DefaultHub
}

func (s externalSource) apparentRepo() string {
	if s.Tag != nil {
		if apparent, imported := s.Tag.Imported(s.Repo); imported {
			return apparent
		}
	}
	return s.Repo
}

func (s externalSource) provides(name string) bool {
	labels, _ := s.Manifest.Lookup(s.Repo, name)
	return len(labels) > 0
}

func (s externalSource) lookup(name string) ([]label.Label, string) {
	labels, hint := s.Manifest.Lookup(s.Repo, name)
	return s.imported(labels, hint)
}

func (s externalSource) imported(labels []label.Label, hint string) ([]label.Label, string) {
	if s.Tag == nil {
		return labels, hint
	}
	var out []label.Label
	for _, l := range labels {
		apparent, imported := s.Tag.Imported(l.Repo)
		switch {
		case imported:
			l.Repo = apparent
		case s.Tag.unreadImport(l.Repo) != "":
			hint = s.Tag.unreadImport(l.Repo)
			continue
		case s.Repo != "":
			hint = fmt.Sprintf("@%s provides it, but %s does not import that repository; add use_repo(%s, %q)", l.Repo, s.Tag.File, s.Tag.Proxy, l.Repo)
			continue
		}
		out = append(out, l)
	}
	return out, hint
}

type taggedSources struct {
	sources        []externalSource
	problems       []lockProblem
	defaultUnknown string
}

func readTaggedSources(c *config.Config, eco string) taggedSources {
	parser := externalParsers[eco]
	if parser.Tag == nil {
		return taggedSources{}
	}
	return Cached(c, "module lock tags", eco, func() taggedSources {
		locks := readHubLocks(c.RepoRoot, *parser.Tag)
		tagged := taggedSources{problems: locks.problems, defaultUnknown: locks.defaultUnknown}
		for _, lock := range locks.locks {
			src, problem := lock.source(parser, absPath(c, lock.path))
			if problem != "" {
				tagged.problems = append(tagged.problems, lockProblem{lock.path, problem})
				continue
			}
			tagged.sources = append(tagged.sources, src)
		}
		return tagged
	})
}

func pathCause(err error) error {
	if failed := (*fs.PathError)(nil); errors.As(err, &failed) {
		return failed.Err
	}
	return err
}

type externalIndex struct {
	parent   *externalIndex
	rel      string
	sources  map[string][]externalSource
	directed map[string]bool
	known    *externalKnown
}

type externalKnown struct {
	mu    sync.Mutex
	byEco map[string][]externalSource
}

func (k *externalKnown) add(eco string, src externalSource) {
	k.mu.Lock()
	defer k.mu.Unlock()
	for _, have := range k.byEco[eco] {
		if have.Path == src.Path && have.Repo == src.Repo {
			return
		}
	}
	k.byEco[eco] = append(k.byEco[eco], src)
}

func (k *externalKnown) list(eco string) []externalSource {
	k.mu.Lock()
	defer k.mu.Unlock()
	return append([]externalSource(nil), k.byEco[eco]...)
}

func inheritedExternal(c *config.Config) *externalIndex {
	if c == nil {
		return nil
	}
	idx := As[*externalIndex](c.Exts[ExternalDirective])
	return idx
}

func ConfigureExternal(c *config.Config, rel string, f *rule.File) []GenerationError {
	parent := inheritedExternal(c)
	if parent != nil && parent.rel == rel {
		return nil
	}
	var sources map[string][]externalSource
	var directed map[string]bool
	known := &externalKnown{byEco: map[string][]externalSource{}}
	if parent != nil {
		sources = parent.sources
		directed = parent.directed
		known = parent.known
	}
	cloned := false
	set := func(eco string, list []externalSource, byDirective bool) {
		if !cloned {
			next := make(map[string][]externalSource, len(sources)+1)
			maps.Copy(next, sources)
			sources = next
			nextDirected := make(map[string]bool, len(directed)+1)
			maps.Copy(nextDirected, directed)
			directed = nextDirected
			cloned = true
		}
		directed[eco] = byDirective
		if len(list) == 0 {
			delete(sources, eco)
			return
		}
		sources[eco] = list
	}
	unread := map[string]*ManifestError{}
	ecos := slices.Sorted(maps.Keys(externalParsers))
	for _, eco := range ecos {
		parser := externalParsers[eco]
		unreadable := func(err error) {
			failed := &ManifestError{Path: path.Join(rel, parser.Discover), Err: err}
			errors.As(err, &failed)
			unread[eco] = failed
			set(eco, []externalSource{{Path: failed.Path, Unread: failed.Error()}}, false)
		}
		if rel != "" && parser.Below != nil {
			below, err := parser.Below(c, rel)
			if err != nil {
				unreadable(err)
			}
			if !below {
				continue
			}
		}
		var here []externalSource
		tagged := readTaggedSources(c, eco)
		for _, src := range tagged.sources {
			if parent == nil {
				known.add(eco, src)
			}
			if packageDir(src.Path) == rel {
				here = append(here, src)
			}
		}
		if len(here) > 0 {
			set(eco, here, false)
		}
		relPath := path.Join(rel, parser.Discover)
		inModule := len(tagged.sources)+len(tagged.problems) > 0
		if len(here) > 0 || inModule && parser.Tag.Hub == "" {
			continue
		}
		found, err := HasManifest(c, relPath)
		if err != nil {
			unreadable(err)
		}
		if !found {
			continue
		}
		if inModule {
			problem := fmt.Sprintf("%s is not the lock of any tag in MODULE.bazel; name it in a tag, or choose a lock with \"# gazelle:%s %s <lock>\" in %s", relPath, ExternalDirective, eco, BuildFilePath(c, rel))
			set(eco, []externalSource{{Path: relPath, Problem: problem}}, false)
			continue
		}
		manifest, err := loadExternal(parser, filepath.Join(c.RepoRoot, filepath.FromSlash(relPath)), relPath)
		if err != nil {
			unreadable(err)
			continue
		}
		if parser.Place != nil {
			manifest = parser.Place(manifest, rel)
		}
		src := externalSource{Repo: parser.hubAt(rel), Path: relPath, Manifest: manifest}
		known.add(eco, src)
		set(eco, []externalSource{src}, false)
	}
	var errs []GenerationError
	fail := func(format string, args ...any) {
		errs = append(errs, GenerationError{Package: InPackage(rel), Message: fmt.Sprintf("dx_external: //%s: ", rel) + fmt.Sprintf(format, args...)})
	}
	declared := map[string]bool{}
	if f != nil {
		for _, d := range f.Directives {
			if d.Key != ExternalDirective {
				continue
			}
			fields := strings.Fields(d.Value)
			if len(fields) < 2 || len(fields) > 3 {
				fail("malformed # gazelle:dx_external %s; want <ecosystem> <path|off> [<repo>]", d.Value)
				continue
			}
			eco, file := fields[0], fields[1]
			parser, ok := externalParsers[eco]
			if !ok {
				fail("unsupported ecosystem %q; supported: %s", eco, strings.Join(ecos, ", "))
				continue
			}
			repo := parser.DefaultRepo
			if len(fields) == 3 {
				if parser.DefaultRepo == "" {
					fail("ecosystem %s takes no repo; its repos are named from module paths", eco)
					continue
				}
				repo = fields[2]
			}
			var list []externalSource
			if declared[eco] {
				list = sources[eco]
			}
			declared[eco] = true
			if file == "off" {
				if len(fields) == 3 {
					fail("malformed # gazelle:dx_external %s; off takes no repo", d.Value)
				}
				set(eco, list, true)
				continue
			}
			relPath := path.Clean(strings.TrimPrefix(file, "//"))
			abs := filepath.Join(c.RepoRoot, filepath.FromSlash(relPath))
			manifest, err := loadExternal(parser, abs, relPath)
			if err != nil {
				fail("%s %s: %v", eco, relPath, err)
				set(eco, list, true)
				continue
			}
			named := []externalSource{{Repo: repo, Path: relPath, Manifest: manifest}}
			if len(fields) == 2 {
				tagged, problem := taggedAt(c, eco, relPath)
				if problem != "" {
					fail("cannot tell the hub of %s: %s; or write the hub after the path in the dx_external line", relPath, problem)
					set(eco, list, true)
					continue
				}
				if len(tagged) > 0 {
					named = tagged
				}
			}
			set(eco, append(slices.Clone(list), named...), true)
		}
	}
	for _, eco := range ecos {
		if failed := unread[eco]; failed != nil && !declared[eco] {
			errs = append(errs, GenerationError{Package: failed.Package(), Message: failed.Error()})
		}
	}
	c.Exts[ExternalDirective] = &externalIndex{parent: parent, rel: rel, sources: sources, directed: directed, known: known}
	return errs
}

func packageDir(file string) string {
	if dir := path.Dir(file); dir != "." {
		return dir
	}
	return ""
}

func taggedAt(c *config.Config, eco, relPath string) ([]externalSource, string) {
	tagged := readTaggedSources(c, eco)
	var named []externalSource
	for _, src := range tagged.sources {
		if src.Path == relPath {
			named = append(named, src)
		}
	}
	if len(named) > 0 || externalParsers[eco].DefaultRepo == "" {
		return named, ""
	}
	for _, problem := range tagged.problems {
		if problem.path == "" || problem.path == relPath {
			return nil, problem.text
		}
	}
	if len(tagged.sources) > 0 {
		return nil, "name it in a tag in MODULE.bazel"
	}
	return nil, ""
}

type sourceOrder struct {
	groups         [][]externalSource
	defaultUnknown string
}

func sourcesFor(c *config.Config, ecosystem string) (sourceOrder, string) {
	order, problems, hint := lookupSources(c, ecosystem)
	if len(problems) > 0 {
		addModuleProblems(problems)
	}
	return order, hint
}

func lookupSources(c *config.Config, ecosystem string) (sourceOrder, []lockProblem, string) {
	idx := inheritedExternal(c)
	if idx == nil {
		return sourceOrder{}, nil, ""
	}
	parser := externalParsers[ecosystem]
	nearest := idx.sources[ecosystem]
	var tagged taggedSources
	if !idx.directed[ecosystem] {
		tagged = readTaggedSources(c, ecosystem)
		if len(tagged.problems) > 0 {
			return sourceOrder{}, tagged.problems, tagged.problems[0].text
		}
	}
	for _, src := range nearest {
		if src.Problem != "" {
			return sourceOrder{}, []lockProblem{{src.Path, src.Problem}}, src.Problem
		}
		if src.Unread != "" {
			return sourceOrder{}, nil, src.Unread
		}
	}
	order, inScope := sourceOrder{}, nearest
	if len(nearest) == 0 {
		order.defaultUnknown, inScope = tagged.defaultUnknown, tagged.sources
	}
	var defaultHub, others []externalSource
	for _, src := range inScope {
		if parser.inDefaultHub(src) {
			defaultHub = append(defaultHub, src)
		} else {
			others = append(others, src)
		}
	}
	order.groups = [][]externalSource{defaultHub, others}
	return order, nil, ""
}

func (p externalParser) replacedBy(src externalSource, nearest []externalSource) bool {
	return slices.ContainsFunc(nearest, func(have externalSource) bool {
		return have.Repo == src.Repo && (have.Path == src.Path || p.Tag != nil && p.Tag.SharedHub)
	})
}

func ExternalLabels(c *config.Config, ecosystem, name string) ([]label.Label, string) {
	order, problem := sourcesFor(c, ecosystem)
	if problem != "" {
		return nil, problem
	}
	hint := ""
	for _, sources := range order.groups {
		found, otherHint := lookupAll(sources, name)
		if i := slices.IndexFunc(sources, func(src externalSource) bool { return src.provides(name) }); i >= 0 {
			if order.defaultUnknown != "" {
				return nil, fmt.Sprintf("@%s provides it, but %s", sources[i].Repo, order.defaultUnknown)
			}
			return found, otherHint
		}
		if hint == "" {
			hint = otherHint
		}
	}
	if ecosystem == "npm" {
		if found := inheritedExternal(c).npmAbove(c, name); len(found) > 0 {
			return found, ""
		}
	}
	return nil, hint
}

func LockedPackage(c *config.Config, ecosystem, name string) []label.Label {
	order, _ := sourcesFor(c, ecosystem)
	for _, sources := range order.groups {
		for _, src := range sources {
			lock, locked := src.Manifest.(*lockManifest)
			if !locked {
				continue
			}
			if _, known := lock.empty[lock.key(name)]; known {
				labels, _ := src.imported([]label.Label{lock.label(src.Repo, lock.key(name))}, "")
				return labels
			}
		}
	}
	return nil
}

func SoleLockedPackage(c *config.Config, ecosystem, name string) (label.Label, bool) {
	order, problem := sourcesFor(c, ecosystem)
	if problem != "" || order.defaultUnknown != "" {
		return label.NoLabel, false
	}
	for _, sources := range order.groups {
		var found []label.Label
		for _, src := range sources {
			lock, locked := src.Manifest.(*lockManifest)
			if !locked {
				continue
			}
			if _, known := lock.empty[lock.key(name)]; known {
				labels, _ := src.imported([]label.Label{lock.label(src.Repo, lock.key(name))}, "")
				found = append(found, labels...)
			}
		}
		if len(found) > 0 {
			return found[0], len(found) == 1
		}
	}
	return label.NoLabel, false
}

func externalProviders(c *config.Config, ecosystem, name string) []label.Label {
	order, problem := sourcesFor(c, ecosystem)
	if problem != "" || order.defaultUnknown != "" {
		return nil
	}
	var out []label.Label
	for _, src := range slices.Concat(order.groups...) {
		if manifest, ok := src.Manifest.(providersManifest); ok {
			out = append(out, manifest.Providers(src.apparentRepo(), name)...)
		}
	}
	return out
}

func externalObjects(c *config.Config, ecosystem, name string) []label.Label {
	order, problem := sourcesFor(c, ecosystem)
	if problem != "" || order.defaultUnknown != "" {
		return nil
	}
	for _, sources := range order.groups {
		var out []label.Label
		for _, src := range sources {
			if manifest, ok := src.Manifest.(objectsManifest); ok {
				found, _ := src.imported(manifest.Objects(src.Repo, name), "")
				out = append(out, found...)
			}
		}
		if len(out) > 0 {
			return out
		}
	}
	return nil
}

func coveringExternal(c *config.Config, ecosystem, name string) []label.Label {
	order, problem := sourcesFor(c, ecosystem)
	if problem != "" {
		return nil
	}
	var out []label.Label
	for _, src := range slices.Concat(order.groups...) {
		if manifest, ok := src.Manifest.(coveringManifest); ok {
			out = append(out, manifest.Covering(src.apparentRepo(), name)...)
		}
	}
	return out
}

func conjoinedExternal(c *config.Config, ecosystem, name string) bool {
	order, _ := sourcesFor(c, ecosystem)
	for _, src := range slices.Concat(order.groups...) {
		if manifest, ok := src.Manifest.(conjoinedManifest); ok && manifest.Conjoined(name) {
			return true
		}
	}
	return false
}

func writtenExternal(c *config.Config, ecosystem, name string, objects bool, depended, inPackage []label.Label) ([]label.Label, string) {
	found, hint := ExternalLabels(c, ecosystem, name)
	if len(found) > 1 && conjoinedExternal(c, ecosystem, name) {
		return found, hint
	}
	if len(found) == 0 && objects {
		found = externalObjects(c, ecosystem, name)
	}
	if len(found) == 1 && !slices.Contains(depended, found[0]) {
		for _, l := range coveringExternal(c, ecosystem, name) {
			if l.Repo == found[0].Repo && l.Pkg == found[0].Pkg && slices.Contains(depended, l) {
				return []label.Label{l}, hint
			}
		}
	}
	if len(found) == 0 {
		for _, l := range sharedHubLabels(c, ecosystem, name) {
			if slices.Contains(depended, l) {
				return []label.Label{l}, ""
			}
		}
		if externalParsers[ecosystem].Renames {
			if named := distributionsNamedAfter(c, ecosystem, name, depended); len(named) == 1 {
				return named, ""
			}
		}
		return nil, hint
	}
	for _, written := range [][]label.Label{depended, inPackage} {
		if len(found) == 1 {
			break
		}
		for _, same := range []func(a, b label.Label) bool{
			func(a, b label.Label) bool { return a == b },
			func(a, b label.Label) bool { return a.Repo == b.Repo },
		} {
			chosen := slices.DeleteFunc(slices.Clone(found), func(l label.Label) bool {
				return !slices.ContainsFunc(written, func(dep label.Label) bool { return same(l, dep) })
			})
			if len(chosen) == 1 {
				return chosen, hint
			}
		}
	}
	return found, hint
}

// Why: a Python lock does not say that pyyaml provides yaml or that griffelib provides griffe, but a target that already depends on it does.
func distributionsNamedAfter(c *config.Config, ecosystem, name string, depended []label.Label) []label.Label {
	squash := func(s string) string { return strings.ReplaceAll(pythonHubName(s), "_", "") }
	top, _, _ := strings.Cut(name, ".")
	module := squash(top)
	sources := readTaggedSources(c, ecosystem).sources
	if idx := inheritedExternal(c); idx != nil {
		sources = slices.Concat(sources, idx.sources[ecosystem])
	}
	hubs := make(map[string]bool, len(sources))
	for _, src := range sources {
		hubs[src.apparentRepo()] = true
	}
	var same, near []label.Label
	for _, dep := range depended {
		switch dist := squash(dep.Pkg); {
		case !hubs[dep.Repo]:
		case dist == module:
			same = append(same, dep)
		case strings.HasPrefix(dist, module) || strings.HasSuffix(dist, module):
			near = append(near, dep)
		}
	}
	if len(same) > 0 {
		return same
	}
	return near
}

// Why: one uv hub can hold several projects, and only the author knows that a target takes a package from another one than its own.
func sharedHubLabels(c *config.Config, ecosystem, name string) []label.Label {
	idx, tag := inheritedExternal(c), externalParsers[ecosystem].Tag
	if idx == nil || idx.directed[ecosystem] || tag == nil || !tag.SharedHub {
		return nil
	}
	shared := slices.DeleteFunc(slices.Clone(readTaggedSources(c, ecosystem).sources), func(src externalSource) bool {
		return !slices.ContainsFunc(idx.sources[ecosystem], func(own externalSource) bool { return own.Repo == src.Repo })
	})
	found, _ := lookupAll(shared, name)
	return found
}

// Why: Node and TypeScript look in the node_modules of every folder above the file, and a workspace keeps the tools its packages share in the devDependencies above them; a runtime dependency taken from there would be missing once published.
func (idx *externalIndex) npmAbove(c *config.Config, name string) []label.Label {
	types := strings.HasPrefix(name, typesScope)
	for ; idx != nil && !idx.directed["npm"]; idx = idx.parent {
		sources := idx.sources["npm"]
		if !types {
			sources = slices.DeleteFunc(slices.Clone(sources), func(src externalSource) bool {
				manifest, npm := src.Manifest.(*npmManifest)
				return !npm || !manifest.tools[NpmPackageName(name)]
			})
		}
		if found, _ := lookupAll(sources, name); len(found) > 0 {
			return found
		}
		if !types && slices.ContainsFunc(idx.sources["npm"], func(src externalSource) bool { return rootsLock(c, src) }) {
			break
		}
	}
	return nil
}

func rootsLock(c *config.Config, src externalSource) bool {
	locked, err := HasManifest(c, path.Join(path.Dir(src.Path), npmLockFile))
	return locked || err != nil
}

func ExternalHubs(c *config.Config, ecosystem string) []string {
	order, _ := sourcesFor(c, ecosystem)
	var hubs []string
	for _, src := range slices.Concat(order.groups...) {
		hubs = append(hubs, src.apparentRepo())
	}
	return hubs
}

func lookupAll(sources []externalSource, name string) ([]label.Label, string) {
	var out []label.Label
	seen := map[label.Label]bool{}
	hint := ""
	for _, src := range sources {
		labels, h := src.lookup(name)
		for _, l := range labels {
			if !seen[l] {
				seen[l] = true
				out = append(out, l)
			}
		}
		if hint == "" && h != "" {
			hint = h + " (" + src.Path + ")"
		}
	}
	if len(out) > 0 {
		return out, ""
	}
	return nil, hint
}

func ExternalLabelsBeside(c *config.Config, ecosystem, repo, beside, name string) []label.Label {
	order, _ := sourcesFor(c, ecosystem)
	inRepo := func(src externalSource, name string) []label.Label {
		labels, _ := src.lookup(name)
		return slices.DeleteFunc(slices.Clone(labels), func(l label.Label) bool { return l.Repo != repo })
	}
	hasBeside := func(src externalSource) bool { return len(inRepo(src, beside)) > 0 }
	first := slices.IndexFunc(order.groups, func(sources []externalSource) bool { return slices.ContainsFunc(sources, hasBeside) })
	if first < 0 {
		return nil
	}
	var out []label.Label
	for _, src := range order.groups[first] {
		if !hasBeside(src) {
			continue
		}
		labels := inRepo(src, name)
		if len(labels) == 0 {
			return nil
		}
		for _, l := range labels {
			if !slices.Contains(out, l) {
				out = append(out, l)
			}
		}
	}
	return out
}

func ExternalElsewhere(c *config.Config, ecosystem, name string) string {
	idx := inheritedExternal(c)
	if idx == nil {
		return ""
	}
	parser, inUse := externalParsers[ecosystem], idx.sources[ecosystem]
	for _, src := range idx.known.list(ecosystem) {
		if parser.replacedBy(src, inUse) {
			continue
		}
		labels, _ := src.lookup(name)
		if len(labels) == 0 {
			continue
		}
		if len(inUse) > 0 {
			return fmt.Sprintf("%s provides it, but this package uses %s; add the dependency there", src.Path, inUse[0].Path)
		}
		directive := ExternalDirective + " " + ecosystem + " " + src.Path
		if src.Repo != "" && src.Tag == nil {
			directive += " " + src.Repo
		}
		return fmt.Sprintf("%s provides it; add \"# gazelle:%s\" to BUILD.bazel", src.Path, directive)
	}
	return ""
}

func noLockHint(c *config.Config, ecosystem, name string) string {
	idx := inheritedExternal(c)
	if idx == nil || idx.directed[ecosystem] || ExternalElsewhere(c, ecosystem, name) != "" {
		return ""
	}
	order, problem := sourcesFor(c, ecosystem)
	if problem != "" || len(slices.Concat(order.groups...)) > 0 {
		return ""
	}
	entry := registryEntry(registryName(ecosystem))
	return fmt.Sprintf("no %s is in scope; %s", entry.declared(), entry.declareLock())
}

func registryName(ecosystem string) string {
	if tag := externalParsers[ecosystem].Tag; tag != nil {
		return tag.Ecosystem
	}
	return ecosystem
}

var errNoSuchFile = errors.New("no such file")

type externalCacheKey struct {
	eco  string
	path string
	size int64
	mod  time.Time
}

type externalCacheEntry struct {
	manifest externalManifest
	err      error
}

var (
	externalCacheMu sync.Mutex
	externalCache   = map[externalCacheKey]externalCacheEntry{}
)

func loadExternal(parser externalParser, abs, relPath string) (externalManifest, error) {
	manifest, err := loadManifest(parser, abs, relPath)
	if err != nil || parser.Listed == nil {
		return manifest, err
	}
	catalog, err := os.ReadFile(filepath.Join(filepath.Dir(abs), filepath.FromSlash(parser.Catalog)))
	if errors.Is(err, fs.ErrNotExist) {
		return manifest, nil
	}
	if err == nil {
		manifest, err = parser.Listed(manifest, StripBOM(catalog))
	}
	if err != nil {
		return nil, &ManifestError{Path: path.Join(path.Dir(relPath), parser.Catalog), Err: pathCause(err)}
	}
	return manifest, nil
}

func loadManifest(parser externalParser, abs, relPath string) (externalManifest, error) {
	info, err := os.Stat(abs)
	if err != nil {
		if os.IsNotExist(err) {
			return nil, errNoSuchFile
		}
		return nil, pathCause(err)
	}
	if info.IsDir() {
		return nil, errDirectory
	}
	key := externalCacheKey{eco: parser.Discover, path: abs, size: info.Size(), mod: info.ModTime()}
	externalCacheMu.Lock()
	entry, ok := externalCache[key]
	externalCacheMu.Unlock()
	if ok {
		return entry.manifest, entry.err
	}
	content, err := os.ReadFile(abs)
	if err != nil {
		return nil, pathCause(err)
	}
	entry.manifest, entry.err = parser.Parse(StripBOM(content), relPath)
	externalCacheMu.Lock()
	externalCache[key] = entry
	externalCacheMu.Unlock()
	return entry.manifest, entry.err
}
