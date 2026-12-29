package rust

import (
	"fmt"
	"path"
	"runtime"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

type CrateRoots struct {
	Dir       string
	RootName  string
	LibRoot   string
	BinRoot   string
	FoundBins []cargoRoot
	TestRoots []string
}

func (r CrateRoots) all() []string {
	var roots []string
	for _, root := range []string{r.LibRoot, r.BinRoot} {
		if root != "" {
			roots = append(roots, root)
		}
	}
	for _, bin := range r.FoundBins {
		roots = append(roots, path.Join(r.Dir, bin.path))
	}
	return append(roots, r.TestRoots...)
}

func DiscoverCrateRoots(dir string, files []string) CrateRoots {
	roots := CrateRoots{Dir: dir, FoundBins: rootsIn(dir, cargoRootDirs[binaryKind], files)}
	join := func(elem ...string) string {
		rel := path.Join(elem...)
		if dir == "" || dir == "." {
			return rel
		}
		return dir + "/" + rel
	}
	lib, bin := join("src", "lib.rs"), join("src", "main.rs")
	testPrefix := join("tests") + "/"
	for _, f := range files {
		switch {
		case f == lib:
			roots.LibRoot = f
		case f == bin:
			roots.BinRoot = f
		case strings.HasPrefix(f, testPrefix):
			rest := strings.TrimPrefix(f, testPrefix)
			if rest != "" && !strings.Contains(rest, "/") && strings.HasSuffix(rest, ".rs") {
				roots.TestRoots = append(roots.TestRoots, f)
			}
		}
	}
	sort.Strings(roots.TestRoots)
	return roots
}

func (r CrateRoots) HasRoots() bool {
	return len(r.all()) > 0
}

type TestTarget struct {
	Name string
	Root string
}

type BinaryTarget struct {
	Name  string
	Crate string
	Test  string
	Root  string
}

type CrateShape struct {
	Dir       string
	Name      string
	LibTarget string
	Binaries  []BinaryTarget
	Tests     []TestTarget
}

func ShapeCrate(roots CrateRoots) (*CrateShape, error) {
	if !roots.HasRoots() {
		return &CrateShape{Dir: roots.Dir}, nil
	}
	base := roots.Dir
	nameSource := path.Base(base)
	if base == "" || base == "." {
		nameSource = roots.RootName
	}
	name, err := common.Normalize(nameSource)
	if err != nil && (roots.LibRoot != "" || roots.BinRoot != "" || len(roots.TestRoots) > 0) {
		if base == "" || base == "." {
			return nil, fmt.Errorf("rust: crate at the workspace root has no usable name; set module(name) in MODULE.bazel or add %s: %w", common.ManifestName("cargo"), err)
		}
		return nil, fmt.Errorf("rust: crate directory %q: %w", roots.Dir, err)
	}
	shape := &CrateShape{Dir: roots.Dir, Name: name}
	var claimants []common.Claimant
	claim := func(target, source string) {
		claimants = append(claimants, common.Claimant{Name: target, Source: source})
	}
	if roots.LibRoot != "" {
		shape.LibTarget = name
		claim(name, roots.LibRoot)
	}
	if roots.BinRoot != "" {
		target := name
		if roots.LibRoot != "" {
			target = common.BinaryName(name)
		}
		shape.Binaries = append(shape.Binaries, BinaryTarget{Name: target, Crate: name, Test: common.UnitTestName(target), Root: roots.BinRoot})
	}
	for _, bin := range roots.FoundBins {
		found := cargoTarget{kind: binaryKind}
		root := path.Join(roots.Dir, bin.path)
		if nameErr := found.setName(bin.name); nameErr != nil {
			return nil, fmt.Errorf("rust: binary root %s: %w", root, nameErr)
		}
		target := found.name
		if target == shape.LibTarget {
			target = common.BinaryName(target)
		}
		shape.Binaries = append(shape.Binaries, BinaryTarget{Name: target, Crate: found.crate(), Test: common.UnitTestName(common.BinaryName(found.name)), Root: root})
	}
	for _, root := range roots.TestRoots {
		stem, normalizeErr := common.Normalize(strings.TrimSuffix(path.Base(root), ".rs"))
		if normalizeErr != nil {
			return nil, fmt.Errorf("rust: integration-test root %s: %w", root, normalizeErr)
		}
		target := IntegrationTestName(stem)
		shape.Tests = append(shape.Tests, TestTarget{Name: target, Root: root})
		claim(target, root)
	}
	if checkErr := common.CheckClaims(nil, nil, claimants); checkErr != nil {
		return nil, checkErr
	}
	return shape, nil
}

func LoadCrate(root string, read func(string) ([]byte, error), exists func(string) bool) (map[string]*FileFacts, error) {
	return newCrateSources(read).load(root, exists)
}

type crateSources struct {
	untested bool
	read     func(string) ([]byte, error)
	parsed   map[string]parsedFile
}

type parsedFile struct {
	facts   *FileFacts
	readErr error
	err     error
}

func newCrateSources(read func(string) ([]byte, error)) *crateSources {
	return &crateSources{read: read, parsed: make(map[string]parsedFile)}
}

func (s *crateSources) parse(file string) parsedFile {
	content, err := s.read(file)
	if err != nil {
		return parsedFile{readErr: err}
	}
	facts, err := cachedFacts(file, content)
	return parsedFile{facts: facts, err: err}
}

func (s *crateSources) parseAhead(roots []string, exists func(string) bool) {
	dirs := make(map[string]string)
	queue := func(files []string, file, moduleDir string) []string {
		if _, queued := dirs[file]; queued {
			return files
		}
		dirs[file] = moduleDir
		return append(files, file)
	}
	var files []string
	for _, root := range roots {
		files = queue(files, root, path.Dir(root))
	}
	for len(files) > 0 {
		s.parseAll(files)
		var next []string
		for _, file := range files {
			facts := s.parsed[file].facts
			if facts == nil {
				continue
			}
			for _, m := range facts.Modules {
				if m.Inline {
					continue
				}
				for _, child := range m.candidates(file, dirs[file]) {
					if exists(child) {
						next = queue(next, child, m.childDir(child))
					}
				}
			}
		}
		files = next
	}
}

func (s *crateSources) parseAll(files []string) {
	parsed := make([]parsedFile, len(files))
	slots := make(chan struct{}, runtime.GOMAXPROCS(0))
	var group sync.WaitGroup
	for i, file := range files {
		if known, ok := s.parsed[file]; ok {
			parsed[i] = known
			continue
		}
		slots <- struct{}{}
		group.Go(func() {
			parsed[i] = s.parse(file)
			<-slots
		})
	}
	group.Wait()
	for i, file := range files {
		s.parsed[file] = parsed[i]
	}
}

func (s *crateSources) facts(root, file string) (*FileFacts, error) {
	p, ok := s.parsed[file]
	if !ok {
		p = s.parse(file)
		s.parsed[file] = p
	}
	if p.readErr != nil {
		return nil, fmt.Errorf("rust: %s: cannot read owned module %s: %v", root, file, p.readErr)
	}
	if p.err != nil {
		return nil, p.err
	}
	c := *p.facts
	c.Modules = slices.Clone(c.Modules)
	c.Uses = slices.Clone(c.Uses)
	c.Externs = slices.Clone(c.Externs)
	c.Locals = slices.Clone(c.Locals)
	c.PathRefs = slices.Clone(c.PathRefs)
	return &c, nil
}

func (s *crateSources) load(root string, exists func(string) bool) (map[string]*FileFacts, error) {
	owned := make(map[string]*FileFacts)
	var visit func(file, moduleDir string, inheritedTest, outerTest bool, parent, parentScope string, stack []string) error
	visit = func(file, moduleDir string, inheritedTest, outerTest bool, parent, parentScope string, stack []string) error {
		if slices.Contains(stack, file) {
			return fmt.Errorf("rust: %s: module cycle through %s", root, strings.Join(append(stack, file), " -> "))
		}
		if _, dup := owned[file]; dup {
			return fmt.Errorf("rust: %s: duplicate module inclusion of %s", root, file)
		}
		facts, err := s.facts(root, file)
		if err != nil {
			return err
		}
		facts.TestOnly = outerTest
		facts.Parent, facts.ParentScope = parent, parentScope
		if inheritedTest || facts.InnerCfgTest {
			facts.CfgTest = true
			for i := range facts.Modules {
				facts.Modules[i].CfgTest = true
			}
			for i := range facts.Uses {
				facts.Uses[i].CfgTest = true
			}
			for i := range facts.Externs {
				facts.Externs[i].CfgTest = true
			}
			for i := range facts.PathRefs {
				facts.PathRefs[i].CfgTest = true
			}
		}
		owned[file] = facts
		for _, m := range facts.Modules {
			if m.Inline {
				continue
			}
			candidates := m.candidates(file, moduleDir)
			var found []string
			for _, c := range candidates {
				if exists(c) {
					found = append(found, c)
				}
			}
			switch len(found) {
			case 0:
				if s.untested && m.CfgTest {
					continue
				}
				return fmt.Errorf("rust: %s: orphan module `%s` declared in %s: no %s; add the source or remove the declaration",
					root, m.Name, file, strings.Join(candidates, " or "))
			case 1:
				if visitErr := visit(found[0], m.childDir(found[0]), inheritedTest || m.CfgTest, outerTest || m.DeclCfgTest, file, m.Scope, append(stack, file)); visitErr != nil {
					return visitErr
				}
			default:
				return fmt.Errorf("rust: %s: ambiguous module `%s` declared in %s: both %s exist; keep exactly one",
					root, m.Name, file, strings.Join(found, " and "))
			}
		}
		return nil
	}
	if err := visit(root, path.Dir(root), false, false, "", "", nil); err != nil {
		return nil, err
	}
	return owned, nil
}

func (m ModuleDecl) candidates(file, moduleDir string) []string {
	dir := moduleDir
	if m.Parent != "" {
		base := moduleDir
		if m.ParentFromFileDir {
			base = path.Dir(file)
		}
		dir = joinRel(base, m.Parent)
	}
	switch {
	case m.Path != "" && m.Parent == "":
		return []string{joinRel(path.Dir(file), m.Path)}
	case m.Path != "":
		return []string{joinRel(dir, m.Path)}
	}
	name := moduleFileName(m.Name)
	return []string{joinRel(dir, name+".rs"), joinRel(dir, name+"/mod.rs")}
}

func (m ModuleDecl) childDir(file string) string {
	if m.Path == "" && path.Base(file) != "mod.rs" {
		return strings.TrimSuffix(file, ".rs")
	}
	return path.Dir(file)
}

func moduleFileName(module string) string { return strings.TrimPrefix(module, "r#") }

func joinRel(fileDir, rel string) string {
	if strings.HasPrefix(rel, "/") {
		return strings.TrimPrefix(path.Clean(rel), "/")
	}
	if fileDir == "" || fileDir == "." {
		return path.Clean(rel)
	}
	return path.Clean(fileDir + "/" + rel)
}
