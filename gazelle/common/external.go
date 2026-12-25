package common

import (
	"errors"
	"fmt"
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

var externalParsers = map[string]externalParser{
	"go": {
		Discover: registryEntry("go").Manifest,
		Tag:      &lockTag{Ecosystem: "go", Upstream: []extensionFile{{"gazelle", "//:extensions.bzl"}}, Lock: "go_mod"},
		Parse:    parseGoModManifest,
	},
	"maven": {
		Discover:    registryEntry("maven").Lock,
		DefaultRepo: registryEntry("maven").Hub,
		Tag:         &lockTag{Ecosystem: "maven", Upstream: []extensionFile{{"rules_jvm_external", "//:extensions.bzl"}}, Class: "install", Hub: "name", DefaultHub: registryEntry("maven").Hub, Lock: "lock_file"},
		Parse:       parseMavenManifest,
	},
	"python": {
		Discover:    registryEntry("uv").Lock,
		DefaultRepo: registryEntry("uv").Hub,
		Tag:         &lockTag{Ecosystem: "uv", Upstream: []extensionFile{{"rules_py", "//uv:extensions.bzl"}}, Hub: "hub_name", Lock: "lock", SharedHub: true},
		Parse:       parseUVLockManifest,
	},
	"pub": {
		Discover:    registryEntry("pub").Lock,
		DefaultRepo: registryEntry("pub").Hub,
		Tag:         &lockTag{Ecosystem: "pub", Upstream: []extensionFile{{"rules_dart", "//dart/pub:extensions.bzl"}, {"rules_flutter", "//flutter/pub:extensions.bzl"}, {"rules_dx", "//flutter:extensions.bzl"}}, Hub: "name", Lock: "lock"},
		Parse:       parsePubLockManifest,
	},
	"hex": {
		Discover:    registryEntry("hex").Lock,
		DefaultRepo: registryEntry("hex").Hub,
		HubPerSet:   true,
		Tag:         &lockTag{Ecosystem: "hex", Hub: "name", Lock: "lock"},
		Parse:       parseHexLockManifest,
	},
	"julia": {
		Discover:    registryEntry("julia").Lock,
		DefaultRepo: registryEntry("julia").Hub,
		HubPerSet:   true,
		Tag:         &lockTag{Ecosystem: "julia", Upstream: []extensionFile{{"rules_julia", "//julia/pkg:extensions.bzl"}}, Hub: "name", Lock: "lockfile"},
		Parse:       parseJuliaLockManifest,
	},
	"nuget": {
		Discover:    registryEntry("nuget").Lock,
		DefaultRepo: registryEntry("nuget").Hub,
		HubPerSet:   true,
		Tag:         &lockTag{Ecosystem: "nuget", Hub: "name", Lock: "lock"},
		Parse:       parseNugetLockManifest,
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
}

func (s externalSource) apparentRepo() string {
	if s.Tag != nil {
		if apparent, imported := s.Tag.Imported(s.Repo); imported {
			return apparent
		}
	}
	return s.Repo
}

func (s externalSource) lookup(name string) ([]label.Label, string) {
	labels, hint := s.Manifest.Lookup(s.Repo, name)
	if s.Tag == nil {
		return labels, hint
	}
	var out []label.Label
	for _, l := range labels {
		apparent, imported := s.Tag.Imported(l.Repo)
		switch {
		case imported:
			l.Repo = apparent
		case s.Repo != "":
			hint = fmt.Sprintf("@%s provides it, but %s does not import that repository; add use_repo(%s, %q)", l.Repo, s.Tag.File, s.Tag.Proxy, l.Repo)
			continue
		}
		out = append(out, l)
	}
	return out, hint
}

type taggedSources struct {
	sources  []externalSource
	problems []string
}

func readTaggedSources(c *config.Config, eco string) taggedSources {
	parser := externalParsers[eco]
	if parser.Tag == nil {
		return taggedSources{}
	}
	return Cached(c, "module lock tags", eco, func() taggedSources {
		locks := readHubLocks(c.RepoRoot, *parser.Tag)
		tagged := taggedSources{problems: locks.problems}
		for _, lock := range locks.locks {
			src, problem := lock.source(parser, absPath(c, lock.path))
			if problem != "" {
				tagged.problems = append(tagged.problems, problem)
				continue
			}
			tagged.sources = append(tagged.sources, src)
		}
		return tagged
	})
}

type unreadableManifest struct{ err error }

func (m unreadableManifest) Lookup(_, _ string) ([]label.Label, string) {
	return nil, "cannot read the manifest: " + m.err.Error()
}

type externalIndex struct {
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

func ConfigureExternal(c *config.Config, rel string, f *rule.File) []string {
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
	ecos := slices.Sorted(maps.Keys(externalParsers))
	for _, eco := range ecos {
		parser := externalParsers[eco]
		unreadable := func(file string, err error) {
			set(eco, append(slices.Clone(sources[eco]), externalSource{Repo: parser.hubAt(rel), Path: file, Manifest: unreadableManifest{err}}), directed[eco])
		}
		if rel != "" && parser.Below != nil {
			below, err := parser.Below(c, rel)
			if failed := (*ManifestError)(nil); errors.As(err, &failed) {
				unreadable(failed.Path, failed.Err)
			}
			if !below {
				continue
			}
		}
		var here []externalSource
		for _, src := range readTaggedSources(c, eco).sources {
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
		if tagged := readTaggedSources(c, eco); len(tagged.sources)+len(tagged.problems) > 0 {
			continue
		}
		relPath := path.Join(rel, parser.Discover)
		if !IsFile(c, relPath) {
			continue
		}
		manifest, err := loadExternal(parser, filepath.Join(c.RepoRoot, filepath.FromSlash(relPath)), relPath)
		if err != nil {
			unreadable(relPath, err)
			continue
		}
		if parser.Place != nil {
			manifest = parser.Place(manifest, rel)
		}
		src := externalSource{Repo: parser.hubAt(rel), Path: relPath, Manifest: manifest}
		known.add(eco, src)
		set(eco, []externalSource{src}, false)
	}
	var errs []string
	if f != nil {
		declared := map[string]bool{}
		for _, d := range f.Directives {
			if d.Key != ExternalDirective {
				continue
			}
			fields := strings.Fields(d.Value)
			if len(fields) < 2 || len(fields) > 3 {
				errs = append(errs, fmt.Sprintf("dx_external: //%s: malformed # gazelle:dx_external %s; want <ecosystem> <path|off> [<repo>]", rel, d.Value))
				continue
			}
			eco, file := fields[0], fields[1]
			parser, ok := externalParsers[eco]
			if !ok {
				errs = append(errs, fmt.Sprintf("dx_external: //%s: unsupported ecosystem %q; supported: %s", rel, eco, strings.Join(ecos, ", ")))
				continue
			}
			repo := parser.DefaultRepo
			if len(fields) == 3 {
				if parser.DefaultRepo == "" {
					errs = append(errs, fmt.Sprintf("dx_external: //%s: ecosystem %s takes no repo; its repos are named from module paths", rel, eco))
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
					errs = append(errs, fmt.Sprintf("dx_external: //%s: malformed # gazelle:dx_external %s; off takes no repo", rel, d.Value))
				}
				set(eco, list, true)
				continue
			}
			relPath := path.Clean(strings.TrimPrefix(file, "//"))
			abs := filepath.Join(c.RepoRoot, filepath.FromSlash(relPath))
			manifest, err := loadExternal(parser, abs, relPath)
			if err != nil {
				errs = append(errs, fmt.Sprintf("dx_external: //%s: %s %s: %v", rel, eco, relPath, err))
				set(eco, list, true)
				continue
			}
			named := []externalSource{{Repo: repo, Path: relPath, Manifest: manifest}}
			if len(fields) == 2 {
				if tagged := taggedAt(c, eco, relPath); len(tagged) > 0 {
					named = tagged
				}
			}
			set(eco, append(slices.Clone(list), named...), true)
		}
	}
	c.Exts[ExternalDirective] = &externalIndex{rel: rel, sources: sources, directed: directed, known: known}
	return errs
}

func packageDir(file string) string {
	if dir := path.Dir(file); dir != "." {
		return dir
	}
	return ""
}

func taggedAt(c *config.Config, eco, relPath string) []externalSource {
	var named []externalSource
	for _, src := range readTaggedSources(c, eco).sources {
		if src.Path == relPath {
			named = append(named, src)
		}
	}
	return named
}

func ExternalLabels(c *config.Config, ecosystem, name string) ([]label.Label, string) {
	idx := inheritedExternal(c)
	if idx == nil {
		return nil, ""
	}
	sources := idx.sources[ecosystem]
	if !idx.directed[ecosystem] {
		tagged := readTaggedSources(c, ecosystem)
		if len(tagged.problems) > 0 {
			addModuleProblems(tagged.problems)
			return nil, tagged.problems[0]
		}
		if len(sources) == 0 {
			sources = tagged.sources
		}
	}
	var out []label.Label
	seen := map[label.Label]bool{}
	hint := ""
	primary := externalParsers[ecosystem].DefaultRepo
	for _, tier := range []func(externalSource) bool{
		func(src externalSource) bool { return primary != "" && src.apparentRepo() == primary },
		func(src externalSource) bool { return primary == "" || src.apparentRepo() != primary },
	} {
		for _, src := range sources {
			if !tier(src) {
				continue
			}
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
	}
	return nil, hint
}

func ExternalElsewhere(c *config.Config, ecosystem, name string) string {
	idx := inheritedExternal(c)
	if idx == nil {
		return ""
	}
	for _, src := range idx.known.list(ecosystem) {
		if slices.ContainsFunc(idx.sources[ecosystem], func(have externalSource) bool { return have.Path == src.Path }) {
			continue
		}
		if labels, _ := src.lookup(name); len(labels) == 0 {
			continue
		}
		directive := ExternalDirective + " " + ecosystem + " " + src.Path
		if src.Repo != "" && src.Tag == nil {
			directive += " " + src.Repo
		}
		return fmt.Sprintf("%s provides it; add \"# gazelle:%s\" to BUILD.bazel", src.Path, directive)
	}
	return ""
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
	info, err := os.Stat(abs)
	if err != nil {
		if os.IsNotExist(err) {
			return nil, errNoSuchFile
		}
		return nil, err
	}
	if info.IsDir() {
		return nil, fmt.Errorf("is a directory")
	}
	key := externalCacheKey{eco: parser.Discover, path: abs, size: info.Size(), mod: info.ModTime()}
	externalCacheMu.Lock()
	entry, ok := externalCache[key]
	externalCacheMu.Unlock()
	if ok {
		return entry.manifest, entry.err
	}
	content, err := os.ReadFile(abs)
	if err == nil {
		entry.manifest, entry.err = parser.Parse(StripBOM(content), relPath)
	} else {
		entry.err = err
	}
	externalCacheMu.Lock()
	externalCache[key] = entry
	externalCacheMu.Unlock()
	return entry.manifest, entry.err
}
