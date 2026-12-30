package common

import (
	"bytes"
	"cmp"
	"crypto/sha256"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"strings"
	"unicode"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func (p *ProjectFolders) sharedTestsIn(c *config.Config, rel string) map[string]bool {
	if p == nil || p.circles == nil {
		return nil
	}
	if m := p.mixtureOfSet(c, rel); m != nil {
		return p.sharedTestsAt(c, rel, setRoots(c, rel, m.into))
	}
	if roots := p.joinedRoots(c, rel); roots != nil {
		return p.sharedTestsAt(c, rel, roots)
	}
	for root := range Ancestors(rel) {
		if !p.IsRoot(c, root) {
			continue
		}
		shared := make(map[string]bool)
		for name := range p.sharedTests(c, root) {
			if below, ok := strings.CutPrefix(path.Join(root, name), rel+"/"); ok {
				shared[below] = true
			}
		}
		return shared
	}
	return p.sharedTests(c, rel)
}

func (p *ProjectFolders) sharedTestsAt(c *config.Config, dir string, roots []string) map[string]bool {
	shared := maps.Clone(p.sharedTests(c, dir))
	for _, root := range roots {
		for name := range p.sharedTests(c, path.Join(dir, root)) {
			if shared == nil {
				shared = make(map[string]bool)
			}
			shared[path.Join(root, name)] = true
		}
	}
	return shared
}

func (p *ProjectFolders) sharedTests(c *config.Config, root string) map[string]bool {
	return Cached(c, "sharedtests"+p.Exts[0], root, func() map[string]bool {
		files := p.tree(c, root)
		return p.circles.sharedTests(absPath(c, root), files, p.Exts, func(file string) bool { return testsByContent(c, path.Join(root, file)) })
	})
}

func (p *ProjectFolders) tree(c *config.Config, root string) []string {
	var files []string
	nested := p.IsRoot(c, root)
	err := WalkFollow(os.DirFS(absPath(c, root)), ".", func(name string, dir bool) error {
		switch {
		case dir && name != "." && (!nested || strings.HasPrefix(path.Base(name), ".")), Excluded(c, path.Join(root, name)):
			if dir {
				return fs.SkipDir
			}
		case !dir && HasExt(name, p.Exts):
			files = append(files, name)
		}
		return nil
	})
	if err != nil {
		return nil
	}
	return files
}

func (s *sourceCircles) sharedTests(dir string, files, exts []string, byContent func(file string) bool) map[string]bool {
	provided := make(map[string]map[string]bool)
	mentioned := make(map[string]map[string]bool)
	for _, file := range files {
		named := s.names.match(file, exts)
		if !named && !byContent(file) {
			continue
		}
		content, err := ReadSource(filepath.Join(dir, file))
		if err != nil {
			continue
		}
		src := s.keep(content)
		if !named && !src.declaresTests() {
			continue
		}
		for _, name := range s.declared(src, file, exts) {
			addTo(provided, src.Package+"."+name, file)
			addTo(mentioned, name, file)
		}
	}
	shared := make(map[string]bool)
	if len(provided) == 0 {
		return shared
	}
	for _, file := range files {
		content, err := ReadSource(filepath.Join(dir, file))
		if err != nil || !mentionsOther(content, mentioned, file) {
			continue
		}
		for _, name := range s.needed(s.keep(content), provided) {
			for provider := range provided[name] {
				if provider != file {
					shared[provider] = true
				}
			}
		}
	}
	return shared
}

func (s *sourceCircles) declared(src ParsedSource, file string, exts []string) []string {
	if src.PackageErr != nil || src.Package == "" {
		return nil
	}
	names := []string{ClassIdentity(path.Base(file), exts)}
	if src.Facade && s.fileClass != nil {
		names = append(names, cmp.Or(src.FacadeName, s.fileClass(stemOf(path.Base(file)))))
	}
	return append(names, src.Definitions...)
}

func addTo(sets map[string]map[string]bool, key, member string) {
	if sets[key] == nil {
		sets[key] = make(map[string]bool)
	}
	sets[key][member] = true
}

func (s *sourceCircles) keep(content []byte) ParsedSource {
	key := sha256.Sum256(content)
	if src, ok := s.read.Load(key); ok {
		return MustAs[ParsedSource](src)
	}
	src := s.parse(content)
	s.read.Store(key, src)
	return src
}

func mentionsOther(content []byte, providers map[string]map[string]bool, file string) bool {
	for word := range bytes.FieldsFuncSeq(content, func(r rune) bool { return r != '_' && r != '$' && !unicode.IsLetter(r) && !unicode.IsDigit(r) }) {
		if files := providers[string(word)]; len(files) > 1 || len(files) == 1 && !files[file] {
			return true
		}
	}
	return false
}
