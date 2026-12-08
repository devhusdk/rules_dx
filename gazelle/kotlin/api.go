package kotlin

import (
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

// APISpec lets a consumer keep the deps behind types its callees expose.
var APISpec = &common.ClassAPISpec{Scan: Scan, Uses: Uses}

// constructor is the member name a class's primary constructor is recorded under.
const constructor = "<init>"

// Scan returns a source's package and, per public top-level class or object, the imported
// types each public member's signature names.
func Scan(content []byte) (string, map[string]map[string][]string, error) {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return "", nil, nil
	}
	pkg, err := packageOf(tree)
	if err != nil {
		return "", nil, err
	}
	imports := explicitImports(tree)
	out := make(map[string]map[string][]string)
	for _, c := range tree.Root.Children() {
		kind := tree.Type(c)
		if kind != "class_declaration" && kind != "object_declaration" || !isPublic(tree, c) {
			continue
		}
		name := typeName(tree, c)
		if name == "" {
			continue
		}
		members := make(map[string][]string)
		collectMembers(tree, c, imports, members)
		if len(members) == 0 {
			continue
		}
		if pkg != "" {
			name = pkg + "." + name
		}
		out[name] = members
	}
	return pkg, out, nil
}

// Uses maps each class a source reaches to the members it reaches on it: calls and
// references on the class name, on values declared with that type, and constructor calls.
// A class is keyed by its imported qualified name, or by its simple name when not explicitly imported.
func Uses(content []byte) map[string]map[string]bool {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	out := make(map[string]map[string]bool)
	if tree.Root == nil {
		return out
	}
	imports := explicitImports(tree)
	key := func(segs []string) string {
		if len(segs) == 1 {
			if fqn, ok := imports[segs[0]]; ok {
				return fqn
			}
		}
		return strings.Join(segs, ".")
	}
	typed := declaredTypes(tree, key)
	add := func(class, member string) {
		if class == "" || member == "" {
			return
		}
		if out[class] == nil {
			out[class] = make(map[string]bool)
		}
		out[class][member] = true
	}
	receiver := func(n *treesitter.Node) string {
		switch tree.Type(n) {
		case "simple_identifier":
			name := tree.Text(n)
			if class, ok := typed[name]; ok {
				return class
			}
			return key([]string{name})
		case "navigation_expression":
			if c := n.Children(); len(c) == 2 && tree.Type(c[0]) == "this_expression" {
				return typed[suffixName(tree, c[1])]
			}
		}
		return ""
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "navigation_expression":
			if c := n.Children(); len(c) == 2 {
				add(receiver(c[0]), suffixName(tree, c[1]))
			}
		case "call_expression":
			if c := n.Children(); len(c) > 0 && tree.Type(c[0]) == "simple_identifier" {
				if _, local := typed[tree.Text(c[0])]; !local {
					add(key([]string{tree.Text(c[0])}), constructor)
				}
			}
		case "callable_reference":
			if t := firstChild(tree, n, "type_identifier"); t != nil {
				add(key([]string{tree.Text(t)}), firstChildText(tree, n, "simple_identifier"))
			}
		}
		return true
	})
	return out
}

// declaredTypes maps each value name in a source to the class it is declared with. A name
// declared without a known type, or with two different types, maps to "" so calls on it
// never match a class.
func declaredTypes(tree *treesitter.Tree, key func([]string) string) map[string]string {
	typed := make(map[string]string)
	declare := func(name, class string) {
		if name == "" {
			return
		}
		if prev, ok := typed[name]; ok && prev != class {
			class = ""
		}
		typed[name] = class
	}
	var visit func(n *treesitter.Node)
	visit = func(n *treesitter.Node) {
		switch tree.Type(n) {
		case "parameter", "class_parameter", "variable_declaration":
			declare(firstChildText(tree, n, "simple_identifier"), declaredClass(tree, n, key))
		case "property_declaration":
			if v := firstChild(tree, n, "variable_declaration"); v != nil {
				class := declaredClass(tree, v, key)
				// val x = Client(...) declares x as a Client.
				if init := firstChild(tree, n, "call_expression"); class == "" && init != nil {
					if callee := init.Child(0); tree.Type(callee) == "simple_identifier" {
						class = key([]string{tree.Text(callee)})
					}
				}
				declare(firstChildText(tree, v, "simple_identifier"), class)
				for _, c := range n.Children() {
					if tree.Type(c) != "variable_declaration" {
						visit(c)
					}
				}
				return
			}
		}
		for _, c := range n.Children() {
			visit(c)
		}
	}
	visit(tree.Root)
	return typed
}

// declaredClass returns the class a declaration's explicit type names, or "".
func declaredClass(tree *treesitter.Tree, n *treesitter.Node, key func([]string) string) string {
	t := firstChild(tree, n, "user_type")
	if t == nil {
		if nullable := firstChild(tree, n, "nullable_type"); nullable != nil {
			t = firstChild(tree, nullable, "user_type")
		}
	}
	if t == nil {
		return ""
	}
	var segs []string
	for _, c := range t.Children() {
		if tree.Type(c) == "type_identifier" {
			segs = append(segs, tree.Text(c))
		}
	}
	if len(segs) == 0 {
		return ""
	}
	return key(segs)
}

func suffixName(tree *treesitter.Tree, suffix *treesitter.Node) string {
	if tree.Type(suffix) != "navigation_suffix" {
		return ""
	}
	return strings.Trim(firstChildText(tree, suffix, "simple_identifier"), "`")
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

// isPublic reports whether a declaration has no visibility modifier other than public.
func isPublic(tree *treesitter.Tree, n *treesitter.Node) bool {
	mods := firstChild(tree, n, "modifiers")
	if mods == nil {
		return true
	}
	for _, m := range mods.Children() {
		if tree.Type(m) == "visibility_modifier" && tree.Text(m) != "public" {
			return false
		}
	}
	return true
}

func collectMembers(tree *treesitter.Tree, class *treesitter.Node, imports map[string]string, into map[string][]string) {
	for _, c := range class.Children() {
		switch tree.Type(c) {
		case "primary_constructor":
			public := isPublic(tree, c)
			for _, p := range c.Children() {
				if tree.Type(p) != "class_parameter" || !isPublic(tree, p) {
					continue
				}
				if hasChild(tree, p, "binding_pattern_kind") {
					addMember(tree, into, imports, firstChildText(tree, p, "simple_identifier"), []*treesitter.Node{p})
				}
				// A caller may leave out a parameter with a default, so its type is not certain to be needed.
				if public && !hasChild(tree, p, "=") {
					addMember(tree, into, imports, constructor, []*treesitter.Node{p})
				}
			}
		case "class_body":
			collectBody(tree, c, imports, into)
		}
	}
}

func collectBody(tree *treesitter.Tree, body *treesitter.Node, imports map[string]string, into map[string][]string) {
	for _, m := range body.Children() {
		if !isPublic(tree, m) {
			continue
		}
		switch tree.Type(m) {
		case "function_declaration":
			var signature []*treesitter.Node
			for _, c := range m.Children() {
				if kind := tree.Type(c); kind != "function_body" && kind != "modifiers" {
					signature = append(signature, c)
				}
			}
			addMember(tree, into, imports, firstChildText(tree, m, "simple_identifier"), signature)
		case "property_declaration":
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
			switch tree.Type(t) {
			case "modifiers", "parameter_modifiers", "annotation":
				// An annotation is not part of the type a caller sees, so it never needs the annotation's jar.
				return false
			case "user_type":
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
