package java

import (
	"fmt"
	"maps"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/java"
)

var grammar = sync.OnceValue(func() *ts.Language { return java.Language() })

func Parse(content []byte) common.ParsedSource {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	pkg, err := treePackage(tree)
	class, main := treeMainClass(tree)
	if class != "" && pkg != "" {
		class = pkg + "." + class
	}
	return common.ParsedSource{Package: pkg, PackageErr: err, Main: main, MainClass: class, Imports: treeImports(tree)}
}

func treeImports(tree *treesitter.Tree) []string {
	set := make(map[string]struct{})
	if tree.Root != nil {
		for _, decl := range tree.Root.Children() {
			if tree.Type(decl) != "import_declaration" {
				continue
			}
			var dotted string
			var static, onDemand bool
			for _, c := range decl.Children() {
				switch tree.Type(c) {
				case "identifier", "scoped_identifier":
					dotted = tree.Dotted(c)
				case "asterisk":
					onDemand = true
				case "static":
					static = true
				}
			}
			if id := importIdentity(dotted, static, onDemand); id != "" {
				set[id] = struct{}{}
			}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func treePackage(tree *treesitter.Tree) (string, error) {
	var names []string
	if tree.Root != nil {
		for _, decl := range tree.Root.Children() {
			if tree.Type(decl) != "package_declaration" {
				continue
			}
			for _, c := range decl.Children() {
				if k := tree.Type(c); k == "identifier" || k == "scoped_identifier" {
					names = append(names, tree.Dotted(c))
				}
			}
		}
	}
	if len(names) > 1 {
		return "", fmt.Errorf("java: duplicate package clause %s", names[0])
	}
	if len(names) == 0 {
		return "", nil
	}
	return names[0], nil
}

func treeMainClass(tree *treesitter.Tree) (string, bool) {
	var best []string
	found := false
	var visit func(n *treesitter.Node, classes []string)
	visit = func(n *treesitter.Node, classes []string) {
		switch tree.Type(n) {
		case "class_declaration", "interface_declaration", "enum_declaration", "record_declaration":
			if name := tree.FirstChild(n, "identifier"); name != nil {
				classes = append(slices.Clone(classes), tree.Text(name))
			}
		case "method_declaration":
			if isMainMethod(tree, n) && (!found || len(classes) < len(best)) {
				best, found = classes, true
			}
		}
		for _, c := range n.Children() {
			visit(c, classes)
		}
	}
	if tree.Root != nil {
		visit(tree.Root, nil)
	}
	return strings.Join(best, "$"), found
}

func isMainMethod(tree *treesitter.Tree, method *treesitter.Node) bool {
	var name string
	var static, void bool
	for _, c := range method.Children() {
		switch tree.Type(c) {
		case "identifier":
			name = tree.Text(c)
		case "void_type":
			void = true
		case "modifiers":
			for _, m := range c.Children() {
				if tree.Type(m) == "static" {
					static = true
				}
			}
		}
	}
	return name == "main" && static && void
}

func importIdentity(dotted string, static, onDemand bool) string {
	dotted = strings.TrimSpace(dotted)
	if !static {
		if onDemand && !IsStdLib(dotted) {
			return dotted + ".*"
		}
		return dotted
	}
	if IsStdLib(dotted) {
		return dotted
	}
	if onDemand {
		return dotted
	}
	i := strings.LastIndexByte(dotted, '.')
	if i < 0 {
		return ""
	}
	return dotted[:i]
}
