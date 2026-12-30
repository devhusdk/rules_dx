package zig

import (
	"fmt"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/zig"
)

var SupportedExts = []string{".zig"}

var TestSourceSuffixes = []string{"_test"}

const LibraryKind = "zig_library"

const BinaryKind = "zig_binary"

const TestKind = "zig_test"

const programRoot = "main.zig"

var ManifestFile = common.ManifestName("zig")

var grammar = sync.OnceValue(func() *ts.Language { return zig.Language() })

func rootHint(args language.GenerateArgs, fail common.FailFunc) string {
	content, ok := common.ReadReported(fail, languageName, args.Dir, args.Rel, ManifestFile)
	if !ok {
		return ""
	}
	return manifestName(content)
}

func importNameBesideManifest(args language.GenerateArgs, r *rule.Rule, fail common.FailFunc) string {
	if path.Base(args.Rel) != "src" || !slices.Contains([]string{"root.zig", programRoot}, r.AttrString("main")) {
		return ""
	}
	parent := path.Dir(args.Rel)
	if parent == "." {
		parent = ""
	}
	content, ok := common.ReadReported(fail, languageName, filepath.Dir(args.Dir), parent, ManifestFile)
	if !ok {
		return ""
	}
	return manifestName(content)
}

func manifestName(src []byte) string {
	src = common.StripBOM(src)
	wrapped := append(append([]byte("const manifest = "), src...), ';')
	tree := treesitter.Parse(grammar(), wrapped)
	defer tree.Release()
	if tree.Root == nil {
		return ""
	}
	var name string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if name != "" {
			return false
		}
		if tree.Type(n) == "initializer_list" {
			name = nameField(tree, n)
			return false
		}
		return true
	})
	return name
}

func nameField(tree *treesitter.Tree, list *treesitter.Node) string {
	for _, f := range list.Children() {
		if tree.Type(f) != "assignment_expression" {
			continue
		}
		kids := f.Children()
		if len(kids) != 3 || tree.Text(kids[0]) != ".name" {
			continue
		}
		return fieldValue(tree, kids[2])
	}
	return ""
}

func fieldValue(tree *treesitter.Tree, v *treesitter.Node) string {
	switch tree.Type(v) {
	case "string":
		return stringContent(tree, v)
	case "field_expression":
		kids := v.Children()
		if len(kids) != 2 || tree.Type(kids[1]) != "identifier" {
			return ""
		}
		id := kids[1]
		for _, c := range id.Children() {
			if tree.Type(c) == "string" {
				return stringContent(tree, c)
			}
		}
		return tree.Text(id)
	}
	return ""
}

var stringUnescaper = strings.NewReplacer(`\"`, `"`, `\\`, `\`)

func stringContent(tree *treesitter.Tree, s *treesitter.Node) string {
	text := strings.TrimSuffix(strings.TrimPrefix(tree.Text(s), `"`), `"`)
	return stringUnescaper.Replace(text)
}

func IsTestSource(name string) bool {
	return common.IsTestSource(name, SupportedExts, TestSourceSuffixes)
}

func IsBuildScript(name string) bool { return path.Base(name) == "build.zig" }

func DirTargetName(dir string) (string, error) { return common.DirTargetName(dir) }

func RootCandidates(name string) []string {
	return []string{name + ".zig", "root.zig", "lib.zig", programRoot}
}

func OrderRootFirst(name, written string, sources []string, runs func(src string) bool) ([]string, error) {
	present := make(map[string]bool, len(sources))
	var top []string
	for _, src := range sources {
		present[src] = true
		if !strings.Contains(src, "/") {
			top = append(top, src)
		}
	}
	root := ""
	for _, cand := range RootCandidates(name) {
		if present[cand] && cand != programRoot {
			root = cand
			break
		}
	}
	if root == "" && len(top) == 1 {
		root = top[0]
	}
	if root == "" && present[written] {
		root = written
	}
	if root == "" && present[programRoot] && !runs(programRoot) {
		root = programRoot
	}
	if root == "" {
		return nil, fmt.Errorf("no module root among %s; name one of %s, or write a zig_library %q with its main", strings.Join(sources, ", "), strings.Join(RootCandidates(name), ", "), name)
	}
	return rootFirst(root, sources), nil
}

func rootFirst(root string, sources []string) []string {
	out := []string{root}
	for _, src := range sources {
		if src != root {
			out = append(out, src)
		}
	}
	return out
}
