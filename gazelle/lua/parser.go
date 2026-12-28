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
	names, _ := parseRequires(content)
	return names
}

type requireScan struct {
	tree     *treesitter.Tree
	probes   map[string]bool
	required map[string]bool
	all      map[string]struct{}
}

func parseRequires(content []byte) (names []string, optional map[string]bool) {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	scan := requireScan{tree: tree, probes: map[string]bool{}, required: map[string]bool{}, all: map[string]struct{}{}}
	if tree.Root != nil {
		scan.probeNames(tree.Root)
		scan.walk(tree.Root, false)
	}
	optional = map[string]bool{}
	for name := range scan.all {
		if !scan.required[name] {
			optional[name] = true
		}
	}
	return slices.Sorted(maps.Keys(scan.all)), optional
}

func (s requireScan) add(name string, optional bool) {
	s.all[name] = struct{}{}
	if !optional {
		s.required[name] = true
	}
}

func (s requireScan) probeNames(root *treesitter.Node) {
	s.tree.Walk(root, func(n *treesitter.Node) bool {
		if s.tree.Type(n) != "assignment_statement" {
			return true
		}
		kids := n.Children()
		if len(kids) == 3 && len(kids[0].Children()) > 0 && len(kids[2].Children()) > 0 && s.isProtected(kids[2].Children()[0]) {
			s.probes[s.tree.Text(kids[0].Children()[0])] = true
		}
		return true
	})
}

func (s requireScan) calledName(n *treesitter.Node) string {
	if s.tree.Type(n) != "function_call" {
		return ""
	}
	kids := n.Children()
	if len(kids) < 2 || s.tree.Type(kids[0]) != "identifier" {
		return ""
	}
	return s.tree.Text(kids[0])
}

func (s requireScan) isProtected(n *treesitter.Node) bool {
	name := s.calledName(n)
	return name == "pcall" || name == "xpcall"
}

func (s requireScan) walk(n *treesitter.Node, optional bool) {
	switch s.calledName(n) {
	case "require":
		kids := n.Children()
		if name, ok := literalArg(s.tree, kids[len(kids)-1]); ok {
			s.add(name, optional)
		}
	case "pcall", "xpcall":
		s.protectedRequire(n)
		optional = true
	}
	if s.tree.Type(n) == "if_statement" {
		s.walkIf(n, optional)
		return
	}
	for _, c := range n.Children() {
		s.walk(c, optional)
	}
}

func (s requireScan) protectedRequire(call *treesitter.Node) {
	kids := call.Children()
	var args []*treesitter.Node
	for _, c := range kids[len(kids)-1].Children() {
		switch s.tree.Type(c) {
		case "(", ")", ",":
		default:
			args = append(args, c)
		}
	}
	module := 1
	if s.calledName(call) == "xpcall" {
		module = 2
	}
	if len(args) != module+1 || s.tree.Type(args[0]) != "identifier" || s.tree.Text(args[0]) != "require" {
		return
	}
	if name, ok := stringText(s.tree, args[module]); ok && isModuleName(name) {
		s.add(name, true)
	}
}

func (s requireScan) walkIf(n *treesitter.Node, optional bool) {
	failedThen, failedElse := false, false
	for _, c := range n.Children() {
		switch s.tree.Type(c) {
		case "if", "then", "end":
		case "block":
			s.walk(c, optional || failedThen)
		case "elseif_statement", "else_statement":
			s.walk(c, optional || failedElse)
		default:
			failedThen, failedElse = s.failed(c), s.succeeded(c)
			s.walk(c, optional)
		}
	}
}

func (s requireScan) succeeded(condition *treesitter.Node) bool {
	return s.isProtected(condition) || s.tree.Type(condition) == "identifier" && s.probes[s.tree.Text(condition)]
}

func (s requireScan) failed(condition *treesitter.Node) bool {
	kids := condition.Children()
	return s.tree.Type(condition) == "unary_expression" && len(kids) == 2 && s.tree.Text(kids[0]) == "not" && s.succeeded(kids[1])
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
