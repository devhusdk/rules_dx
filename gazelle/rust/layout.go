package rust

import (
	"fmt"
	"path"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

type CrateRoots struct {
	Dir       string
	RootName  string
	LibRoot   string
	BinRoot   string
	TestRoots []string
}

func DiscoverCrateRoots(dir string, files []string) CrateRoots {
	roots := CrateRoots{Dir: dir}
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
	return r.LibRoot != "" || r.BinRoot != "" || len(r.TestRoots) > 0
}

type TestTarget struct {
	Name string
	Root string
}

type CrateShape struct {
	Dir         string
	Name        string
	LibTarget   string
	BinTarget   string
	Tests       []TestTarget
	LibUnitTest bool
	BinUnitTest bool
}

func ShapeCrate(roots CrateRoots, libUnitTest, binUnitTest bool) (*CrateShape, error) {
	if !roots.HasRoots() {
		return &CrateShape{Dir: roots.Dir}, nil
	}
	base := roots.Dir
	nameSource := path.Base(base)
	if base == "" || base == "." {
		nameSource = roots.RootName
	}
	name, err := common.Normalize(nameSource)
	if err != nil {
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
		if roots.LibRoot != "" {
			shape.BinTarget = common.BinaryName(name)
		} else {
			shape.BinTarget = name
		}
		claim(shape.BinTarget, roots.BinRoot)
	}
	for _, root := range roots.TestRoots {
		stem, err := common.Normalize(strings.TrimSuffix(path.Base(root), ".rs"))
		if err != nil {
			return nil, fmt.Errorf("rust: integration-test root %s: %w", root, err)
		}
		target := IntegrationTestName(stem)
		shape.Tests = append(shape.Tests, TestTarget{Name: target, Root: root})
		claim(target, root)
	}
	if libUnitTest && roots.LibRoot != "" {
		target := common.UnitTestName(shape.LibTarget)
		shape.LibUnitTest = true
		claim(target, roots.LibRoot+" [unit]")
	}
	if binUnitTest && roots.BinRoot != "" {
		target := common.UnitTestName(shape.BinTarget)
		shape.BinUnitTest = true
		claim(target, roots.BinRoot+" [unit]")
	}
	if err := common.CheckClaims(nil, nil, claimants); err != nil {
		return nil, err
	}
	return shape, nil
}

func LoadCrate(root string, read func(string) ([]byte, error), exists func(string) bool) (map[string]*FileFacts, error) {
	return newCrateSources(read).load(root, exists)
}

// crateSources reads and parses each file once for all crate roots of a
// package: integration tests sharing tests/common/mod.rs, or targets that
// #[path]-include one module, would otherwise re-parse it per root.
type crateSources struct {
	read   func(string) ([]byte, error)
	parsed map[string]parsedFile
}

type parsedFile struct {
	facts   *FileFacts
	readErr error
	err     error
}

func newCrateSources(read func(string) ([]byte, error)) *crateSources {
	return &crateSources{read: read, parsed: make(map[string]parsedFile)}
}

// facts returns a copy because load marks the root's test context on it.
func (s *crateSources) facts(root, file string) (*FileFacts, error) {
	p, ok := s.parsed[file]
	if !ok {
		var content []byte
		content, p.readErr = s.read(file)
		if p.readErr == nil {
			p.facts, p.err = ParseFacts(file, content)
		}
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
		for _, s := range stack {
			if s == file {
				return fmt.Errorf("rust: %s: module cycle through %s", root, strings.Join(append(stack, file), " -> "))
			}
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
			facts.HasCfgTest = true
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
			dir := moduleDir
			if m.Parent != "" {
				base := moduleDir
				if m.ParentFromFileDir {
					base = path.Dir(file)
				}
				dir = joinRel(base, m.Parent)
			}
			var candidates []string
			switch {
			case m.Path != "" && m.Parent == "":
				candidates = []string{joinRel(path.Dir(file), m.Path)}
			case m.Path != "":
				candidates = []string{joinRel(dir, m.Path)}
			default:
				candidates = []string{
					joinRel(dir, m.Name+".rs"),
					joinRel(dir, m.Name+"/mod.rs"),
				}
			}
			var found []string
			for _, c := range candidates {
				if exists(c) {
					found = append(found, c)
				}
			}
			switch len(found) {
			case 0:
				return fmt.Errorf("rust: %s: orphan module `%s` declared in %s: no %s; add the source or remove the declaration",
					root, m.Name, file, strings.Join(candidates, " or "))
			case 1:
				childDir := path.Dir(found[0])
				if path.Base(found[0]) != "mod.rs" {
					childDir = strings.TrimSuffix(found[0], ".rs")
				}
				if err := visit(found[0], childDir, inheritedTest || m.CfgTest, outerTest || m.DeclCfgTest, file, m.Scope, append(stack, file)); err != nil {
					return err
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

func joinRel(fileDir, rel string) string {
	if strings.HasPrefix(rel, "/") {
		return strings.TrimPrefix(path.Clean(rel), "/")
	}
	if fileDir == "" || fileDir == "." {
		return path.Clean(rel)
	}
	return path.Clean(fileDir + "/" + rel)
}
