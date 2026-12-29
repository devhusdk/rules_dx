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
	var inherited, named []string
	var mojoRole bool
	if tree.Root != nil {
		tree.Walk(tree.Root, func(n *treesitter.Node) bool {
			switch tree.Type(n) {
			case "eval_expression":
				return false
			case "use_statement":
				named = append(named, collectUse(tree, n, set)...)
				mojoRole = mojoRole || composesMojoRoles(tree, n)
				return false
			case "attribute":
				switch tree.Text(tree.FirstChild(n, "attribute_name")) {
				case "isa", "does":
					if value := strings.Fields(tree.Text(tree.FirstChild(n, "attribute_value"))); len(value) > 0 {
						named = append(named, value[0])
					}
				}
			case "package_statement", "class_statement", "role_statement":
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
			case "method_call_expression":
				if tree.Text(tree.FirstChild(n, "bareword")) == mojoTester && tree.Text(tree.FirstChild(n, "method")) == "new" {
					named = append(named, firstName(tree, n)...)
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
	if mojoRole || slices.ContainsFunc(objectSystems, func(name string) bool { _, ok := set[name]; return ok }) {
		named = append(named, inherited...)
	}
	for _, name := range named {
		if !declared[name] {
			addModule(set, name)
		}
	}
	return slices.Sorted(maps.Keys(set))
}

var objectSystems = []string{"Moo", "Moo::Role", "Moose", "Moose::Role", "MooseX::Singleton", "Mouse", "Mouse::Role", "Role::Tiny", "Role::Tiny::With"}

const mojoTester = "Test::Mojo"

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

func firstName(tree *treesitter.Tree, call *treesitter.Node) []string {
	arg := tree.Following(call, "(")
	if tree.Type(arg) == "list_expression" {
		arg = arg.Children()[0]
	}
	switch tree.Type(arg) {
	case "autoquoted_bareword":
		return []string{tree.Text(arg)}
	case "string_literal", "interpolated_string_literal":
		return []string{tree.Text(tree.FirstChild(arg, "string_content"))}
	}
	return nil
}

func composesMojoRoles(tree *treesitter.Tree, n *treesitter.Node) bool {
	return tree.Text(tree.FirstChild(n, "package")) == "Mojo::Base" && strings.Contains(tree.Text(n), "-role")
}

func collectUse(tree *treesitter.Tree, n *treesitter.Node, set map[string]struct{}) []string {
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
		return nil
	}
	addModule(set, module)
	if module == "if" {
		module, args = conditionalUse(tree, args)
		addModule(set, module)
	}
	if module == "aliased" {
		return firstLiteral(tree, args)
	}
	if !slices.Contains(parentLoaders, module) || strings.Contains(tree.Text(n), "-norequire") {
		return nil
	}
	var parents []string
	for _, a := range args {
		tree.Walk(a, func(c *treesitter.Node) bool {
			if tree.Type(c) == "string_content" {
				parents = append(parents, strings.Fields(tree.Text(c))...)
			}
			return true
		})
	}
	return parents
}

func conditionalUse(tree *treesitter.Tree, args []*treesitter.Node) (string, []*treesitter.Node) {
	for _, a := range args {
		if tree.Type(a) != "list_expression" {
			continue
		}
		if items := a.Children(); len(items) > 2 {
			return strings.Join(firstLiteral(tree, items[2:]), ""), items[min(4, len(items)):]
		}
	}
	return "", nil
}

func firstLiteral(tree *treesitter.Tree, nodes []*treesitter.Node) []string {
	if len(nodes) == 0 {
		return nil
	}
	switch n := nodes[0]; tree.Type(n) {
	case "list_expression":
		return firstLiteral(tree, n.Children())
	case "bareword", "autoquoted_bareword":
		return []string{tree.Text(n)}
	case "string_literal", "interpolated_string_literal", "quoted_word_list":
		if words := strings.Fields(tree.Text(tree.FirstChild(n, "string_content"))); len(words) > 0 {
			return words[:1]
		}
	}
	return nil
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
	for part := range strings.SplitSeq(name, "::") {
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
