package python

import (
	"bytes"
	"path"
	"slices"
	"strconv"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
)

func ownPaths(content []byte) []string {
	if !bytes.Contains(content, []byte("__file__")) {
		return nil
	}
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	e := &pyPaths{tree: tree, bound: bindings(tree), seen: make(map[string]bool)}
	var paths []string
	var visit func(n *ts.Node)
	visit = func(n *ts.Node) {
		if found, ok := e.eval(n); ok {
			if !common.IsFolderPath(found) && !strings.Contains(found, common.SelfPath) {
				paths = append(paths, found)
			}
			return
		}
		for _, c := range n.Children() {
			visit(c)
		}
	}
	visit(tree.Root)
	slices.Sort(paths)
	return slices.Compact(paths)
}

type pyPaths struct {
	tree  *treesitter.Tree
	bound map[string]*ts.Node
	seen  map[string]bool
}

func bindings(tree *treesitter.Tree) map[string]*ts.Node {
	values, count := make(map[string]*ts.Node), make(map[string]int)
	tree.Walk(tree.Root, func(n *ts.Node) bool {
		if kind := tree.Type(n); kind == "assignment" || kind == "augmented_assignment" {
			left := n.ChildByFieldName("left", grammar())
			if left == nil || tree.Type(left) != "identifier" {
				return true
			}
			name := tree.Text(left)
			count[name]++
			values[name] = nil
			if kind == "assignment" && atModuleLevel(tree, n) {
				values[name] = n.ChildByFieldName("right", grammar())
			}
		}
		return true
	})
	for name, n := range count {
		if n > 1 {
			values[name] = nil
		}
	}
	return values
}

func atModuleLevel(tree *treesitter.Tree, n *ts.Node) bool {
	parent := n.Parent()
	if parent != nil && tree.Type(parent) == "expression_statement" {
		parent = parent.Parent()
	}
	return parent != nil && tree.Type(parent) == "module"
}

func (e *pyPaths) field(n *ts.Node, name string) *ts.Node {
	return n.ChildByFieldName(name, grammar())
}

func (e *pyPaths) literal(n *ts.Node) (string, bool) {
	text, ok := pythonString(e.tree, n)
	return text, ok && !strings.HasPrefix(text, "/") && !strings.Contains(text, `\`)
}

func (e *pyPaths) join(folder string, args []*ts.Node) (string, bool) {
	parts := []string{folder}
	for _, arg := range args {
		part, ok := e.literal(arg)
		if !ok {
			return "", false
		}
		parts = append(parts, part)
	}
	return path.Join(parts...), true
}

func (e *pyPaths) eval(n *ts.Node) (string, bool) {
	switch e.tree.Type(n) {
	case "identifier":
		return e.name(e.tree.Text(n))
	case "parenthesized_expression":
		for _, c := range n.Children() {
			if c.IsNamed() {
				return e.eval(c)
			}
		}
	case "attribute":
		object, attribute := e.field(n, "object"), e.field(n, "attribute")
		if object != nil && attribute != nil && e.tree.Text(attribute) == "parent" {
			found, ok := e.eval(object)
			return common.ParentPath(found), ok
		}
	case "subscript":
		value, index := e.field(n, "value"), e.field(n, "subscript")
		if value == nil || index == nil || e.tree.Type(value) != "attribute" {
			return "", false
		}
		object, attribute := e.field(value, "object"), e.field(value, "attribute")
		levels, err := strconv.Atoi(e.tree.Text(index))
		if object == nil || attribute == nil || e.tree.Text(attribute) != "parents" || err != nil || levels < 0 {
			return "", false
		}
		found, ok := e.eval(object)
		for range levels + 1 {
			found = common.ParentPath(found)
		}
		return found, ok
	case "binary_operator":
		left, right, operator := e.field(n, "left"), e.field(n, "right"), e.field(n, "operator")
		if left == nil || right == nil || operator == nil || e.tree.Text(operator) != "/" {
			return "", false
		}
		folder, ok := e.eval(left)
		if !ok {
			return "", false
		}
		return e.join(folder, []*ts.Node{right})
	case "call":
		return e.call(n)
	}
	return "", false
}

func (e *pyPaths) name(name string) (string, bool) {
	if name == "__file__" {
		return common.SelfPath, true
	}
	value := e.bound[name]
	if value == nil || e.seen[name] {
		return "", false
	}
	e.seen[name] = true
	defer delete(e.seen, name)
	return e.eval(value)
}

func (e *pyPaths) call(n *ts.Node) (string, bool) {
	function, list := e.field(n, "function"), e.field(n, "arguments")
	if function == nil || list == nil || e.tree.Type(list) != "argument_list" {
		return "", false
	}
	var args []*ts.Node
	for _, c := range list.Children() {
		if c.IsNamed() && e.tree.Type(c) != "comment" {
			args = append(args, c)
		}
	}
	if object, attribute := e.field(function, "object"), e.field(function, "attribute"); object != nil && attribute != nil {
		if found, ok := e.eval(object); ok {
			switch e.tree.Text(attribute) {
			case "resolve", "absolute":
				return found, len(args) == 0
			case "joinpath":
				return e.join(found, args)
			case "with_name":
				if len(args) != 1 {
					return "", false
				}
				return e.join(common.ParentPath(found), args)
			}
			return "", false
		}
	}
	if len(args) == 0 {
		return "", false
	}
	first, ok := e.eval(args[0])
	if !ok {
		return "", false
	}
	switch e.tree.Text(function) {
	case "str", "os.fspath", "os.path.abspath", "os.path.realpath", "os.path.normpath", "abspath", "realpath", "normpath":
		return first, len(args) == 1
	case "os.path.dirname", "dirname":
		return common.ParentPath(first), len(args) == 1
	case "os.path.join", "path.join", "join", "Path", "pathlib.Path", "PurePath", "pathlib.PurePath":
		return e.join(first, args[1:])
	}
	return "", false
}
