package lua

import (
	"maps"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/lua"
)

var grammar = sync.OnceValue(func() *ts.Language { return lua.Language() })

func ParseImports(content []byte) []string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	set := make(map[string]struct{})
	if tree.Root != nil {
		tree.Walk(tree.Root, func(n *treesitter.Node) bool {
			if tree.Type(n) != "function_call" {
				return true
			}
			kids := n.Children()
			if len(kids) < 2 || tree.Type(kids[0]) != "identifier" {
				return true
			}
			switch tree.Text(kids[0]) {
			case "pcall", "xpcall":
				return false
			case "require":
				if name, ok := literalArg(tree, kids[len(kids)-1]); ok {
					set[name] = struct{}{}
				}
			}
			return true
		})
	}
	return slices.Sorted(maps.Keys(set))
}

func literalArg(tree *treesitter.Tree, args *treesitter.Node) (string, bool) {
	if tree.Type(args) != "arguments" {
		return "", false
	}
	var str *treesitter.Node
	for _, c := range args.Children() {
		switch tree.Type(c) {
		case "(", ")":
		case "string":
			if str != nil {
				return "", false
			}
			str = c
		default:
			return "", false
		}
	}
	if str == nil {
		return "", false
	}
	name, ok := stringText(tree, str)
	if !ok || !isModuleName(name) {
		return "", false
	}
	return name, true
}

func stringText(tree *treesitter.Tree, str *treesitter.Node) (string, bool) {
	if tree.Type(str) != "string" {
		return "", false
	}
	var content *treesitter.Node
	for _, c := range str.Children() {
		switch tree.Type(c) {
		case "string_content":
			if content != nil {
				return "", false
			}
			content = c
		case "escape_sequence":
			return "", false
		}
	}
	if content == nil {
		return "", false
	}
	return tree.Text(content), true
}

func isModuleName(name string) bool {
	if name == "" || strings.ContainsAny(name, "/\\ \t\r\n") {
		return false
	}
	return !slices.Contains(strings.Split(name, "."), "")
}
