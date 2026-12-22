package perl

import (
	"maps"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/perl"
)

var grammar = sync.OnceValue(func() *ts.Language { return perl.Language() })

func ParseImports(content []byte) []string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	set := make(map[string]struct{})
	declared := make(map[string]bool)
	var inherited []string
	if tree.Root != nil {
		tree.Walk(tree.Root, func(n *treesitter.Node) bool {
			switch tree.Type(n) {
			case "eval_expression":
				return false
			case "use_statement":
				collectUse(tree, n, set)
				return false
			case "package_statement":
				for _, c := range n.Children() {
					if tree.Type(c) == "package" {
						declared[tree.Text(c)] = true
					}
				}
			case "require_expression":
				for _, c := range n.Children() {
					if tree.Type(c) == "bareword" {
						addModule(set, tree.Text(c))
					}
				}
				for _, path := range literalArgs(tree, n) {
					addModuleFile(set, path)
				}
			case "function_call_expression", "ambiguous_function_call_expression":
				args := literalArgs(tree, n)
				switch tree.Text(tree.FirstChild(n, "function")) {
				case "use_ok", "require_ok":
					if len(args) > 0 {
						addModule(set, args[0])
						addModuleFile(set, args[0])
					}
				case "extends", "with":
					inherited = append(inherited, args...)
				}
			}
			return true
		})
	}
	if slices.ContainsFunc(objectSystems, func(name string) bool { _, ok := set[name]; return ok }) {
		for _, name := range inherited {
			if !declared[name] {
				addModule(set, name)
			}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

var objectSystems = []string{"Moo", "Moo::Role", "Moose", "Moose::Role", "Mouse", "Mouse::Role", "Role::Tiny", "Role::Tiny::With"}

var parentLoaders = []string{"Mojo::Base", "base", "parent"}

func literalArgs(tree *treesitter.Tree, n *treesitter.Node) []string {
	var out []string
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "list_expression":
			out = append(out, literalArgs(tree, c)...)
		case "string_literal", "interpolated_string_literal", "quoted_word_list":
			out = append(out, strings.Fields(tree.Text(tree.FirstChild(c, "string_content")))...)
		}
	}
	return out
}

func collectUse(tree *treesitter.Tree, n *treesitter.Node, set map[string]struct{}) {
	var module string
	var args []*treesitter.Node
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "package":
			if module == "" {
				module = tree.Text(c)
			}
		case "use", "no", ";", "number", "version":
		default:
			args = append(args, c)
		}
	}
	if module == "" {
		return
	}
	addModule(set, module)
	if !slices.Contains(parentLoaders, module) || strings.Contains(tree.Text(n), "-norequire") {
		return
	}
	for _, a := range args {
		tree.Walk(a, func(c *treesitter.Node) bool {
			if tree.Type(c) == "string_content" {
				for _, name := range strings.Fields(tree.Text(c)) {
					addModule(set, name)
				}
			}
			return true
		})
	}
}

func addModule(set map[string]struct{}, name string) {
	if isModuleName(name) {
		set[name] = struct{}{}
	}
}

func addModuleFile(set map[string]struct{}, path string) {
	if module, ok := strings.CutSuffix(path, ".pm"); ok {
		addModule(set, strings.ReplaceAll(module, "/", "::"))
	}
}

func isModuleName(name string) bool {
	if name == "" {
		return false
	}
	for _, part := range strings.Split(name, "::") {
		if part == "" {
			return false
		}
		for i, r := range part {
			switch {
			case r == '_' || r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= 0x80:
			case r >= '0' && r <= '9' && i > 0:
			default:
				return false
			}
		}
	}
	return true
}
