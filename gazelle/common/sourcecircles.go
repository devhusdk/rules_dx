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

type sourceCircles struct {
	parse      func(content []byte) ParsedSource
	candidates func(name string) []string
	names      TestNames
	read       sync.Map
}

func NewJVMSourceRoots(exts []string, tests TestNames, parse func(content []byte) ParsedSource) *ProjectFolders {
	circles := &sourceCircles{parse: parse, candidates: JVMCandidates, names: tests}
	p := &ProjectFolders{Exts: exts, IsRoot: isJVMSourceRoot, circles: circles}
	p.closes = func(c *config.Config, root string, files []string) bool {
		return circles.closes(absPath(c, root), files, exts, p.sharedTests(c, root))
	}
	return p
}

func NewSourceRoots(exts, trees []string, isRoot func(c *config.Config, rel string) bool, folderNeeds func(dir string, files []string) map[string]map[string]bool) *ProjectFolders {
	return &ProjectFolders{Exts: exts, IsRoot: isRoot, trees: trees, closes: func(c *config.Config, root string, files []string) bool {
		return hasCircle(folderNeeds(absPath(c, root), files))
	}}
}

func isJVMSourceRoot(_ *config.Config, rel string) bool {
	set, lang := path.Split(rel)
	switch {
	case lang == "java", lang == "kotlin", lang == "scala", strings.HasPrefix(lang, "scala-"):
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
		for _, src := range LocalSources(file, r, "srcs") {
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
	files := found.files
	entries, err := readDir(c, root)
	if err != nil {
		return false
	}
	for _, entry := range entries {
		if !entry.IsDir() && HasExt(entry.Name(), p.Exts) && !Excluded(c, path.Join(root, entry.Name())) {
			files = append(slices.Clip(files), entry.Name())
		}
	}
	return p.closes(c, root, files)
}

func (s *sourceCircles) closes(dir string, files, exts []string, shared map[string]bool) bool {
	provided := make(map[string]map[string]bool)
	provide := func(name, folder string) {
		if provided[name] == nil {
			provided[name] = make(map[string]bool)
		}
		provided[name][folder] = true
	}
	sources := make(map[string][]ParsedSource)
	for _, file := range files {
		content, err := ReadSource(filepath.Join(dir, file))
		if err != nil {
			continue
		}
		parsed := s.keep(content)
		if s.names.isTest(file, exts, parsed) && !shared[file] {
			continue
		}
		folder := path.Dir(file)
		parsed = parsed.in(filepath.Join(dir, folder))
		if parsed.PackageErr != nil || parsed.Package == "" {
			continue
		}
		sources[folder] = append(sources[folder], parsed)
		provide(parsed.Package, folder)
		provide(parsed.Package+"."+ClassIdentity(path.Base(file), exts), folder)
		for _, name := range parsed.Definitions {
			provide(parsed.Package+"."+name, folder)
		}
	}
	needs := make(map[string]map[string]bool, len(sources))
	for folder, parsed := range sources {
		needs[folder] = make(map[string]bool)
		for _, src := range parsed {
			for _, name := range s.needed(src, provided) {
				for provider := range provided[name] {
					if provider != folder {
						needs[folder][provider] = true
					}
				}
			}
		}
	}
	return hasCircle(needs)
}

func (s *sourceCircles) needed(src ParsedSource, provided map[string]map[string]bool) []string {
	var names []string
	for _, name := range src.Imports {
		for _, candidate := range append([]string{name}, s.candidates(name)...) {
			if provided[candidate] != nil {
				names = append(names, candidate)
				break
			}
		}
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
