package common

import (
	"bytes"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

type TestNames struct {
	Prefix   string
	Suffixes []string

	FrameworkSuffixes map[string]string
}

func (n TestNames) patterns() string {
	var out []string
	if n.Prefix != "" {
		out = append(out, n.Prefix+"*")
	}
	for _, suffix := range n.Suffixes {
		out = append(out, "*"+suffix)
	}
	return strings.Join(out, ", ")
}

func (n TestNames) match(name string, exts []string) bool {
	return IsTestSource(name, exts, n.Suffixes) || n.prefixed(name, exts) || len(n.frameworks(name, exts)) > 0
}

func (n TestNames) frameworks(name string, exts []string) []string {
	var found []string
	for suffix, framework := range n.FrameworkSuffixes {
		if IsTestSource(name, exts, []string{suffix}) {
			found = append(found, framework)
		}
	}
	return found
}

func (n TestNames) prefixed(name string, exts []string) bool {
	rest, ok := strings.CutPrefix(ClassIdentity(filepath.Base(name), exts), n.Prefix)
	return ok && n.Prefix != "" && rest != "" && !StartsLower(rest)
}

func (n TestNames) isTest(name string, exts []string, src ParsedSource) bool {
	return !src.TestHelper && (IsTestSource(name, exts, n.Suffixes) || src.TestCases && (n.prefixed(name, exts) || slices.ContainsFunc(n.frameworks(name, exts), src.uses)))
}

var testParents = []string{"Test", "Tests", "TestCase", "TestBase", "Suite", "Spec", "Specification"}

const jmhPackage = "org.openjdk.jmh."

func HasBenchmarks(tree *treesitter.Tree, imports []string) bool {
	if tree.Root == nil {
		return false
	}
	imported := slices.ContainsFunc(imports, func(imp string) bool { return strings.HasPrefix(imp, jmhPackage) })
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if kind := tree.Type(n); kind == "marker_annotation" || kind == "annotation" {
			name, _, _ := strings.Cut(strings.TrimPrefix(tree.Text(n), "@"), "(")
			name = strings.TrimSpace(name)
			found = found || name == jmhPackage+"annotations.Benchmark" || imported && name == "Benchmark"
		}
		return !found
	})
	return found
}

func isJMHImport(imp string) bool { return strings.HasPrefix(imp, jmhPackage) }

func HasTestCases(tree *treesitter.Tree, parentKind string) bool {
	if tree.Root == nil {
		return false
	}
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "annotation", "marker_annotation":
			found = found || isTestAnnotation(tree, n)
		case parentKind:
			name := typeName(strings.TrimPrefix(tree.Text(n), "extends"))
			found = found || slices.ContainsFunc(testParents, func(suffix string) bool { return strings.HasSuffix(name, suffix) })
		}
		return !found
	})
	return found
}

func isTestAnnotation(tree *treesitter.Tree, n *treesitter.Node) bool {
	name := typeName(strings.TrimPrefix(tree.Text(n), "@"))
	return strings.HasSuffix(name, "Test") || slices.Contains([]string{"RunWith", "Suite", "TestFactory", "TestTemplate"}, name)
}

func MayHoldTests(tree *treesitter.Tree, class *treesitter.Node, parentKinds ...string) bool {
	found := slices.ContainsFunc(parentKinds, func(kind string) bool { return tree.FirstChild(class, kind) != nil })
	tree.Walk(class, func(n *treesitter.Node) bool {
		kind := tree.Type(n)
		found = found || (kind == "annotation" || kind == "marker_annotation") && isTestAnnotation(tree, n)
		return !found
	})
	return found
}

func (p ParsedSource) OnlyProgram() bool {
	return p.Main && !p.TestCases && len(p.TestClasses) == 0
}

func (p ParsedSource) testsBeside(class string) bool {
	return slices.ContainsFunc(p.TestClasses, func(name string) bool { return name != class })
}

func typeName(text string) string {
	text = strings.TrimSpace(text)
	if i := strings.IndexAny(text, "(<[{ \t\r\n"); i >= 0 {
		text = text[:i]
	}
	return text[strings.LastIndexByte(text, '.')+1:]
}

type testHelpers struct {
	parse  func(content []byte) ParsedSource
	exts   []string
	named  TestNames
	names  map[string]bool
	shared map[string]bool

	byContent bool
	layout    bool
	benches   bool
	declared  map[string]bool
	read      map[string]ParsedSource
	present   map[string]bool
	testDir   bool

	absorbed map[string]ParsedSource
}

func (h *testHelpers) start(args language.GenerateArgs, projects *ProjectFolders) {
	h.names = make(map[string]bool)
	h.shared = projects.sharedTestsIn(args.Config, args.Rel)
	h.declared = make(map[string]bool)
	clear(h.read)
	h.testDir = h.layout && inTestLocation(args.Rel)
	h.present = make(map[string]bool)
	for _, name := range slices.Concat(args.RegularFiles, args.GenFiles) {
		h.present[name] = true
	}
	for _, name := range args.RegularFiles {
		named := h.named.match(name, h.exts)
		tested := h.testDir && HasExt(name, h.exts)
		if !named && !((h.byContent || h.benches || tested) && HasExt(name, h.exts)) {
			continue
		}
		content, err := ReadSource(filepath.Join(args.Dir, name))
		if err != nil {
			continue
		}
		if !named && !h.byContent && !tested && !bytes.Contains(content, []byte(jmhPackage)) {
			continue
		}
		src := h.parse(content)
		h.read[string(content)] = src
		if !named {
			h.declared[name] = src.hasTests() || h.benches && src.Benchmarks
			if tested && !h.shared[name] && src.declaresTests() {
				file := path.Join(args.Rel, name)
				if underMaven(args.Config, args.Rel) {
					NoticeSkippedFile(file, "holds tests that nothing runs: under Maven a test file is named "+h.named.patterns())
				} else {
					h.declared[name] = true
				}
			}
			continue
		}
		file := path.Join(args.Rel, name)
		unrun := h.layout && !src.TestCases && inMainSourceSet(path.Dir(file))
		h.names[name] = unrun || !h.named.isTest(name, h.exts, src) || leftOutBySurefire(args.Config, file)
	}
}

func (h *testHelpers) in(name string) bool { return h.names[name] }

func (h *testHelpers) removed(name string) bool {
	return h.testDir && !h.present[name] && !strings.Contains(name, "/") && HasExt(name, h.exts)
}

func (h *testHelpers) take(content []byte) ParsedSource {
	if src, ok := h.absorbed[string(content)]; ok {
		return src
	}
	src, ok := h.read[string(content)]
	if !ok {
		return h.parse(content)
	}
	delete(h.read, string(content))
	return src
}
