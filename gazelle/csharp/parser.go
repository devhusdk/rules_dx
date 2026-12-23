package csharp

import (
	"fmt"
	"maps"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/c_sharp"
)

var grammar = sync.OnceValue(func() *ts.Language { return c_sharp.Language() })

func Parse(content []byte) common.ParsedSource {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	pkg, err := treePackage(tree)
	return common.ParsedSource{Package: pkg, PackageErr: err, Main: treeDefinesMain(tree), Imports: treeImports(tree), Facts: treeFacts(tree)}
}

func treeImports(tree *treesitter.Tree) []string {
	set := make(map[string]struct{})
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "using_directive":
			target := n.Children()
			isType := false
			for i, c := range target {
				switch tree.Type(c) {
				case "static":
					isType = true
				case "=":
					isType = true
					target = target[i+1:]
				}
			}
			for _, c := range target {
				for _, name := range targetNames(tree, c) {
					if isType {
						name = foldTypeTarget(name)
					}
					set[name] = struct{}{}
				}
			}
			return false
		case "block", "class_declaration", "struct_declaration", "method_declaration":
			return false
		}
		return true
	})
	return slices.Sorted(maps.Keys(set))
}

func isName(tree *treesitter.Tree, n *treesitter.Node) bool {
	switch tree.Type(n) {
	case "identifier", "qualified_name", "alias_qualified_name", "generic_name":
		return true
	}
	return false
}

func plainName(tree *treesitter.Tree, n *treesitter.Node) string {
	var b strings.Builder
	tree.Walk(n, func(c *treesitter.Node) bool {
		switch tree.Type(c) {
		case "comment", "type_argument_list":
			return false
		case "alias_qualified_name":
			b.WriteString(plainName(tree, c.Child(c.ChildCount()-1)))
			return false
		}
		if c.ChildCount() == 0 {
			b.WriteString(strings.TrimPrefix(tree.Text(c), "@"))
		}
		return true
	})
	return b.String()
}

func targetNames(tree *treesitter.Tree, target *treesitter.Node) []string {
	var names []string
	var visit func(n *treesitter.Node, inName bool)
	visit = func(n *treesitter.Node, inName bool) {
		name := isName(tree, n)
		if name && !inName {
			if full := plainName(tree, n); n == target || strings.Contains(full, ".") {
				names = append(names, full)
			}
		}
		inName = name || inName && tree.Type(n) != "type_argument_list"
		for _, c := range n.Children() {
			visit(c, inName)
		}
	}
	visit(target, false)
	return names
}

func treePackage(tree *treesitter.Tree) (string, error) {
	var names []string
	collectNamespaces(tree, tree.Root, "", &names)
	if len(names) == 0 {
		return "", nil
	}
	for _, name := range names {
		if name != names[0] {
			return "", fmt.Errorf("csharp: duplicate namespace declaration %s", names[0])
		}
	}
	return names[0], nil
}

func collectNamespaces(tree *treesitter.Tree, n *treesitter.Node, prefix string, names *[]string) (declaresTypes bool) {
	if n == nil {
		return false
	}
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "namespace_declaration", "file_scoped_namespace_declaration":
			full := prefix
			for _, k := range c.Children() {
				if kind := tree.Type(k); kind == "identifier" || kind == "qualified_name" {
					full = plainName(tree, k)
					if prefix != "" {
						full = prefix + "." + full
					}
					break
				}
			}
			before := len(*names)
			direct := collectNamespaces(tree, c, full, names)
			if full != "" && (direct || len(*names) == before) {
				*names = append(*names, full)
			}
		case "class_declaration", "struct_declaration", "interface_declaration", "enum_declaration",
			"record_declaration", "record_struct_declaration", "delegate_declaration":
			declaresTypes = true
		case "block", "method_declaration":
		default:
			if collectNamespaces(tree, c, prefix, names) {
				declaresTypes = true
			}
		}
	}
	return declaresTypes
}

func treeDefinesMain(tree *treesitter.Tree) bool {
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if found {
			return false
		}
		switch tree.Type(n) {
		case "global_statement":
			found = tree.Text(n) != ";"
			return false
		case "class_declaration", "struct_declaration", "interface_declaration", "record_declaration", "record_struct_declaration":
			return tree.FirstChild(n, "type_parameter_list") == nil
		case "method_declaration":
			found = isEntryPoint(tree, n)
			return false
		case "block":
			return false
		}
		return true
	})
	return found
}

var (
	mainParametersRe = regexp.MustCompile(`^\((?:(?:params)?(?:string|(?:System\.)?String)\[\]\??@?\w+)?\)$`)
	mainResultRe     = regexp.MustCompile(`^(?:void|int|(?:[\w.:]+[.:])?Task(?:<int>)?)$`)
)

func isEntryPoint(tree *treesitter.Tree, method *treesitter.Node) bool {
	var name, result, parameters string
	hasBody := false
	children := method.Children()
	for i, c := range children {
		switch tree.Type(c) {
		case "identifier":
			name = strings.TrimPrefix(tree.Text(c), "@")
			if i > 0 {
				result = compact(tree, children[i-1])
			}
		case "type_parameter_list":
			return false
		case "parameter_list":
			parameters = compact(tree, c)
		case "block", "arrow_expression_clause":
			hasBody = true
		}
	}
	return hasBody && name == "Main" && hasModifier(tree, method, "static") &&
		mainResultRe.MatchString(result) && mainParametersRe.MatchString(parameters)
}

func compact(tree *treesitter.Tree, n *treesitter.Node) string {
	return strings.Join(strings.Fields(tree.Dotted(n)), "")
}

func hasModifier(tree *treesitter.Tree, n *treesitter.Node, name string) bool {
	return slices.ContainsFunc(n.Children(), func(c *treesitter.Node) bool {
		return tree.Type(c) == "modifier" && tree.Text(c) == name
	})
}

func foldTypeTarget(dotted string) string {
	if IsStdLib(dotted) {
		return dotted
	}
	if i := strings.LastIndexByte(dotted, '.'); i >= 0 && IsStdLib(dotted[:i]) {
		return dotted[:i]
	}
	return dotted
}

func namespaceCandidates(name string) []string {
	i := strings.LastIndexByte(name, '.')
	if i <= 0 {
		return nil
	}
	return []string{name[:i]}
}
