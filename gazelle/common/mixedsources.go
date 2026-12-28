package common

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	absorbedLanguage = "java"
	absorbedExt      = ".java"
)

var absorbingLanguages = []string{"kotlin", "scala"}

type mixture struct {
	into  *ProjectFolders
	files map[string]bool
}

func jvmProject(languageName string) *ProjectFolders {
	for _, p := range projectFolders {
		if p.circles != nil && p.circles.language == languageName {
			return p
		}
	}
	return nil
}

func (p *ProjectFolders) absorbs() bool {
	return p != nil && p.circles != nil && slices.Contains(absorbingLanguages, p.circles.language)
}

func (p *ProjectFolders) sharesSources() bool {
	return p != nil && p.circles != nil && (p.absorbs() || p.circles.language == absorbedLanguage)
}

func mixtureAt(c *config.Config, dir string) *mixture {
	return Cached(c, "mixture", dir, func() *mixture {
		java := jvmProject(absorbedLanguage)
		if java == nil {
			return nil
		}
		for _, name := range absorbingLanguages {
			if into := jvmProject(name); into != nil {
				if files := java.mixedInto(c, dir, into); files != nil {
					return &mixture{into: into, files: files}
				}
			}
		}
		return nil
	})
}

func (p *ProjectFolders) mixtureOf(c *config.Config, dir string) *mixture {
	if !p.sharesSources() {
		return nil
	}
	m := mixtureAt(c, dir)
	if m == nil || p != m.into && p.circles.language != absorbedLanguage {
		return nil
	}
	return m
}

func (p *ProjectFolders) mixtureOfSet(c *config.Config, dir string) *mixture {
	if path.Base(path.Dir(dir)) != "src" {
		return nil
	}
	m := p.mixtureOf(c, dir)
	if m == nil || setRoots(c, dir, m.into) == nil {
		return nil
	}
	return m
}

func (p *ProjectFolders) mixedInto(c *config.Config, dir string, into *ProjectFolders) map[string]bool {
	roots := setRoots(c, dir, into)
	own, other := p.filesAt(c, dir, roots), into.filesAt(c, dir, roots)
	if len(own) == 0 || len(other) == 0 {
		return nil
	}
	claimed, listed := into.claimedAt(c, dir, own)
	own = slices.DeleteFunc(own, func(file string) bool { return claimed[file] })
	var sources []circleSource
	collect := func(by *ProjectFolders, files []string) map[string]bool {
		shared := by.sharedTestsAt(c, dir, roots)
		library := make(map[string]bool)
		for _, file := range files {
			src, ok := by.circles.load(absPath(c, dir), file, by.Exts, shared[file])
			if !ok {
				continue
			}
			library[file] = true
			src.node = by.nodeOf(c, dir, file, roots, into)
			sources = append(sources, src)
		}
		return library
	}
	library := collect(p, own)
	if len(library) == 0 || len(collect(into, other)) == 0 || !listed && !circleAmong(sources) {
		return nil
	}
	return library
}

func setRoots(c *config.Config, dir string, into *ProjectFolders) []string {
	if path.Base(path.Dir(dir)) != "src" {
		return nil
	}
	roots := []string{absorbedLanguage, into.circles.language}
	for _, root := range roots {
		rel := path.Join(dir, root)
		if _, err := readDir(c, rel); err != nil || HasBuildFile(c, rel) || Excluded(c, rel) {
			return nil
		}
	}
	return roots
}

func (p *ProjectFolders) filesAt(c *config.Config, dir string, roots []string) []string {
	files := p.direct(c, dir)
	for _, root := range roots {
		for _, file := range p.filesAt(c, path.Join(dir, root), nil) {
			files = append(files, path.Join(root, file))
		}
	}
	if p.IsRoot(c, dir) {
		files = append(files, p.sources(c, dir).files...)
	}
	return files
}

func (p *ProjectFolders) direct(c *config.Config, dir string) []string {
	entries, err := readDir(c, dir)
	if err != nil {
		return nil
	}
	var files []string
	for _, entry := range entries {
		if !entry.IsDir() && HasExt(entry.Name(), p.Exts) && !Excluded(c, path.Join(dir, entry.Name())) {
			files = append(files, entry.Name())
		}
	}
	return files
}

func (p *ProjectFolders) nodeOf(c *config.Config, dir, file string, roots []string, into *ProjectFolders) string {
	node := func(folder string) string { return folder + ":" + p.circles.language }
	folder, root := path.Join(dir, path.Dir(file)), dir
	if top, _, nested := strings.Cut(file, "/"); nested && len(roots) > 0 {
		root = path.Join(dir, top)
		if into.mixtureOf(c, root) != nil {
			return root
		}
	}
	switch {
	case p.IsRoot(c, root) && joinsCircles(c, root):
		return node(root)
	case folder != root && into.mixtureOf(c, folder) != nil:
		return folder
	}
	return node(folder)
}

func (p *ProjectFolders) claimedAt(c *config.Config, dir string, files []string) (claimed map[string]bool, listed bool) {
	claimed = make(map[string]bool)
	file := BuildFile(c, dir)
	if file == nil {
		return claimed, false
	}
	name, err := ProjectLibraryName(language.GenerateArgs{Config: c, Rel: dir, File: file})
	if err != nil {
		return claimed, false
	}
	kind := mappedKind(c.KindMap, p.circles.language+"_library")
	for _, r := range file.Rules {
		if strings.HasSuffix(r.Kind(), "_test") {
			continue
		}
		ours := r.Kind() == kind && (r.Name() == name || r.Name() == name+"_"+p.circles.language)
		for _, src := range LocalSources(file, r, "srcs") {
			switch {
			case !slices.Contains(files, src):
			case ours:
				listed = true
			default:
				claimed[src] = true
			}
		}
	}
	return claimed, listed
}

func (p *ProjectFolders) mixedRoot(c *config.Config, rel string) (string, bool) {
	if !p.sharesSources() {
		return "", false
	}
	if p.mixtureOfSet(c, rel) != nil {
		return rel, true
	}
	for dir := range Ancestors(rel) {
		if p.IsRoot(c, dir) {
			set, name := path.Dir(dir), path.Base(dir)
			if m := p.mixtureOf(c, set); m != nil && slices.Contains(setRoots(c, set, m.into), name) {
				return set, true
			}
			return dir, p.mixtureOf(c, dir) != nil
		}
		if HasBuildFile(c, dir) {
			break
		}
	}
	return "", false
}

func (p *ProjectFolders) setSources(c *config.Config, set string, roots []string) projectSources {
	found := projectSources{folders: make(map[string]bool)}
	for _, root := range roots {
		rel := path.Join(set, root)
		if err := p.sources(c, rel).err; err != nil {
			found.err = err
			return found
		}
		for _, file := range p.filesAt(c, rel, nil) {
			found.add(set, path.Join(root, file))
		}
	}
	return found
}

func (h *testHelpers) absorb(args language.GenerateArgs, files map[string]bool) {
	clear(h.absorbed)
	java := jvmProject(absorbedLanguage)
	for file := range files {
		if content, err := ReadSource(filepath.Join(args.Dir, file)); err == nil {
			h.absorbed[string(content)] = java.circles.take(content)
		}
	}
}
