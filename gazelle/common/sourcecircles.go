package common

import (
	"crypto/sha256"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const JavaTemplates = "java-templates"

type sourceCircles struct {
	language   string
	fileClass  func(stem string) string
	parse      func(content []byte) ParsedSource
	candidates func(name string) []string
	names      TestNames
	module     string
	read       sync.Map
}

type circleSource struct {
	by       *sourceCircles
	src      ParsedSource
	node     string
	provides []string
}

func NewJVMSourceRoots(languageName string, exts []string, tests TestNames, parse func(content []byte) ParsedSource, fileClass func(stem string) string) *ProjectFolders {
	circles := &sourceCircles{language: languageName, fileClass: fileClass, parse: parse, candidates: JVMCandidates, names: tests}
	p := &ProjectFolders{Exts: exts, IsRoot: isJVMSourceRoot, circles: circles}
	p.closes = func(c *config.Config, root string, files []string) bool {
		return circles.closes(absPath(c, root), files, exts, p.sharedTests(c, root))
	}
	return p
}

func (p *ProjectFolders) WithModules(file string) *ProjectFolders {
	p.circles.module = file
	return p
}

func (p *ProjectFolders) declaresModule(c *config.Config, root string) bool {
	return p != nil && p.circles != nil && p.circles.module != "" && p.IsRoot(c, root) && slices.Contains(p.direct(c, root), p.circles.module)
}

func (p *ProjectFolders) holdsTests(c *config.Config, root string) bool {
	return Cached(c, "holdstests"+p.Exts[0], root, func() bool {
		return slices.ContainsFunc(p.tree(c, root), func(file string) bool { return p.circles.names.match(file, p.Exts) })
	})
}

func (p *ProjectFolders) isTestModule(c *config.Config, root, file string) bool {
	return p.declaresModule(c, root) && file == p.circles.module && p.holdsTests(c, root)
}

func NewSourceRoots(exts, trees []string, isRoot func(c *config.Config, rel string) bool, folderNeeds func(dir string, files []string) map[string]map[string]bool) *ProjectFolders {
	return &ProjectFolders{Exts: exts, IsRoot: isRoot, trees: trees, closes: func(c *config.Config, root string, files []string) bool {
		return hasCircle(folderNeeds(absPath(c, root), files))
	}}
}

func isJVMSourceRoot(_ *config.Config, rel string) bool {
	set, lang := path.Split(rel)
	switch {
	case lang == "java", lang == JavaTemplates, lang == "kotlin", lang == "scala", strings.HasPrefix(lang, "scala-"):
		src := path.Dir(path.Clean(set))
		return path.Base(src) == "src"
	}
	return false
}

func (s *sourceCircles) take(content []byte) ParsedSource {
	if src, ok := s.read.LoadAndDelete(sha256.Sum256(content)); ok {
		return MustAs[ParsedSource](src)
	}
	return s.parse(content)
}

func joinsCircles(c *config.Config, root string) bool {
	return Cached(c, "circles", root, func() bool {
		for _, p := range projectFolders {
			if p.closes != nil && p.IsRoot(c, root) && (p.listed(c, root) || p.circular(c, root)) {
				return true
			}
		}
		return false
	})
}

func (p *ProjectFolders) listed(c *config.Config, root string) bool {
	file := BuildFile(c, root)
	if file == nil {
		return false
	}
	for _, r := range file.Rules {
		for _, src := range slices.Concat(LocalSources(file, r, "srcs"), LocalSources(file, r, "hdrs")) {
			top, _, nested := strings.Cut(src, "/")
			if nested && !slices.Contains(p.trees, top) && HasExt(src, p.Exts) {
				return true
			}
		}
	}
	return false
}

func (p *ProjectFolders) circular(c *config.Config, root string) bool {
	found := p.sources(c, root)
	if found.err != nil {
		return true
	}
	if len(found.files) == 0 {
		return false
	}
	if p.declaresModule(c, root) && !p.holdsTests(c, root) {
		return true
	}
	return p.closes(c, root, slices.Concat(found.files, p.direct(c, root)))
}

func (s *sourceCircles) closes(dir string, files, exts []string, shared map[string]bool) bool {
	var sources []circleSource
	for _, file := range files {
		if src, ok := s.load(dir, file, exts, shared[file]); ok {
			src.node = path.Dir(file)
			sources = append(sources, src)
		}
	}
	return circleAmong(sources)
}

func (s *sourceCircles) load(dir, file string, exts []string, shared bool) (circleSource, bool) {
	content, err := ReadSource(filepath.Join(dir, file))
	if err != nil {
		return circleSource{}, false
	}
	src := s.keep(content)
	if s.names.isTest(file, exts, src) && !shared {
		return circleSource{}, false
	}
	src = src.in(filepath.Join(dir, path.Dir(file)))
	found := circleSource{by: s, src: src}
	if src.PackageErr != nil || src.Package == "" {
		return found, true
	}
	found.provides = []string{src.Package}
	for _, name := range s.declared(src, file, exts) {
		found.provides = append(found.provides, src.Package+"."+name)
	}
	return found, true
}

func circleAmong(sources []circleSource) bool {
	provided := make(map[string]map[string]bool)
	for _, source := range sources {
		for _, name := range source.provides {
			addTo(provided, name, source.node)
		}
	}
	needs := make(map[string]map[string]bool)
	for _, source := range sources {
		if len(source.provides) == 0 {
			continue
		}
		if needs[source.node] == nil {
			needs[source.node] = make(map[string]bool)
		}
		for _, name := range source.by.needed(source.src, provided) {
			for provider := range provided[name] {
				if provider != source.node {
					needs[source.node][provider] = true
				}
			}
		}
	}
	return hasCircle(needs)
}

func (s *sourceCircles) needed(src ParsedSource, provided map[string]map[string]bool) []string {
	var names []string
	for _, name := range src.Imports {
		names = append(names, s.imported(name, src.Origins[name], func(candidate string) bool { return provided[candidate] != nil })...)
	}
	for _, scope := range src.Unqualified {
		for _, name := range scope.Names {
			for _, pkg := range scope.Packages {
				if provided[pkg+"."+name] != nil {
					names = append(names, pkg+"."+name)
					break
				}
			}
		}
	}
	return names
}

func (s *sourceCircles) imported(name string, origins []ImportOrigin, provided func(name string) bool) []string {
	candidates := append([]string{name}, s.candidates(name)...)
	if len(origins) == 0 {
		origins = []ImportOrigin{{}}
	}
	var names []string
	for _, origin := range origins {
	enclosing:
		for _, pkg := range append(slices.Clone(origin.Packages), "") {
			for _, candidate := range candidates {
				if full := JoinDot(pkg, candidate); provided(full) {
					names = append(names, full)
					break enclosing
				}
			}
		}
	}
	return names
}

func hasCircle(needs map[string]map[string]bool) bool {
	done := make(map[string]bool)
	var closes func(folder string) bool
	closes = func(folder string) bool {
		if finished, open := done[folder]; open {
			return !finished
		}
		done[folder] = false
		for next := range needs[folder] {
			if closes(next) {
				return true
			}
		}
		done[folder] = true
		return false
	}
	for folder := range needs {
		if closes(folder) {
			return true
		}
	}
	return false
}
