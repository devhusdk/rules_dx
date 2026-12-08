package kotlin

import (
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

// APISpec lets a consumer keep the deps behind types its callees expose.
var APISpec = &common.APISpec{Exposed: ExposedTypes, Used: UsedNames}

// ExposedTypes maps each top-level class or object to its members and, per member,
// the imported types its public signature names.
func ExposedTypes(content []byte) map[string]map[string][]string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	pkg := ""
	for _, h := range topLevel(tree, "package_header") {
		pkg, _ = identifier(tree, h)
	}
	imports := explicitImports(tree)
	out := make(map[string]map[string][]string)
	for _, c := range tree.Root.Children() {
		kind := tree.Type(c)
		if kind != "class_declaration" && kind != "object_declaration" || isPrivate(tree, c) {
			continue
		}
		name := typeName(tree, c)
		if name == "" {
			continue
		}
		members := make(map[string][]string)
		collectMembers(tree, c, name, imports, members)
		if len(members) == 0 {
			continue
		}
		if pkg != "" {
			name = pkg + "." + name
		}
		out[name] = members
	}
	return out
}

// UsedNames returns every identifier a source mentions.
func UsedNames(content []byte) map[string]bool {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	used := make(map[string]bool)
	if tree.Root == nil {
		return used
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if kind := tree.Type(n); kind == "simple_identifier" || kind == "type_identifier" {
			used[strings.Trim(tree.Text(n), "`")] = true
		}
		return true
	})
	return used
}

func explicitImports(tree *treesitter.Tree) map[string]string {
	imports := make(map[string]string)
	for _, h := range topLevel(tree, "import_header") {
		name, ok := identifier(tree, h)
		if !ok {
			continue
		}
		simple := name[strings.LastIndex(name, ".")+1:]
		wildcard := false
		for _, c := range h.Children() {
			switch tree.Type(c) {
			case "wildcard_import":
				wildcard = true
			case "import_alias":
				for _, a := range c.Children() {
					if tree.Type(a) == "type_identifier" {
						simple = tree.Text(a)
					}
				}
			}
		}
		if !wildcard {
			imports[simple] = name
		}
	}
	return imports
}

func typeName(tree *treesitter.Tree, n *treesitter.Node) string {
	for _, c := range n.Children() {
		if tree.Type(c) == "type_identifier" {
			return tree.Text(c)
		}
	}
	return ""
}

func isPrivate(tree *treesitter.Tree, n *treesitter.Node) bool {
	for _, c := range n.Children() {
		if tree.Type(c) != "modifiers" {
			continue
		}
		for _, m := range c.Children() {
			if tree.Type(m) == "visibility_modifier" && tree.Text(m) == "private" {
				return true
			}
		}
	}
	return false
}

func collectMembers(tree *treesitter.Tree, class *treesitter.Node, className string, imports map[string]string, into map[string][]string) {
	for _, c := range class.Children() {
		switch tree.Type(c) {
		case "primary_constructor":
			var params []*treesitter.Node
			for _, p := range c.Children() {
				if tree.Type(p) != "class_parameter" {
					continue
				}
				params = append(params, p)
				if hasChild(tree, p, "binding_pattern_kind") && !isPrivate(tree, p) {
					addMember(tree, into, imports, firstChildText(tree, p, "simple_identifier"), []*treesitter.Node{p})
				}
			}
			addMember(tree, into, imports, className, params)
		case "class_body":
			collectBody(tree, c, imports, into)
		}
	}
}

func collectBody(tree *treesitter.Tree, body *treesitter.Node, imports map[string]string, into map[string][]string) {
	for _, m := range body.Children() {
		switch tree.Type(m) {
		case "function_declaration":
			if isPrivate(tree, m) {
				continue
			}
			var signature []*treesitter.Node
			for _, c := range m.Children() {
				if kind := tree.Type(c); kind != "function_body" && kind != "modifiers" {
					signature = append(signature, c)
				}
			}
			addMember(tree, into, imports, firstChildText(tree, m, "simple_identifier"), signature)
		case "property_declaration":
			if isPrivate(tree, m) {
				continue
			}
			for _, c := range m.Children() {
				if tree.Type(c) == "variable_declaration" {
					addMember(tree, into, imports, firstChildText(tree, c, "simple_identifier"), []*treesitter.Node{c})
				}
			}
		case "companion_object":
			if inner := firstChild(tree, m, "class_body"); inner != nil {
				collectBody(tree, inner, imports, into)
			}
		}
	}
}

func addMember(tree *treesitter.Tree, into map[string][]string, imports map[string]string, member string, signature []*treesitter.Node) {
	if member == "" {
		return
	}
	for _, n := range signature {
		tree.Walk(n, func(t *treesitter.Node) bool {
			if tree.Type(t) == "user_type" {
				if fqn := importedType(tree, t, imports); fqn != "" {
					into[member] = appendUnique(into[member], fqn)
				}
			}
			return true
		})
	}
}

func importedType(tree *treesitter.Tree, t *treesitter.Node, imports map[string]string) string {
	var segs []string
	for _, c := range t.Children() {
		if tree.Type(c) == "type_identifier" {
			segs = append(segs, tree.Text(c))
		}
	}
	if len(segs) == 0 {
		return ""
	}
	if fqn, ok := imports[segs[0]]; ok {
		return fqn
	}
	if len(segs) > 1 {
		return strings.Join(segs, ".")
	}
	return ""
}

func firstChild(tree *treesitter.Tree, n *treesitter.Node, kind string) *treesitter.Node {
	for _, c := range n.Children() {
		if tree.Type(c) == kind {
			return c
		}
	}
	return nil
}

func hasChild(tree *treesitter.Tree, n *treesitter.Node, kind string) bool {
	return firstChild(tree, n, kind) != nil
}

func firstChildText(tree *treesitter.Tree, n *treesitter.Node, kind string) string {
	if c := firstChild(tree, n, kind); c != nil {
		return tree.Text(c)
	}
	return ""
}

func appendUnique(list []string, v string) []string {
	i := sort.SearchStrings(list, v)
	if i < len(list) && list[i] == v {
		return list
	}
	list = append(list, "")
	copy(list[i+1:], list[i:])
	list[i] = v
	return list
}
