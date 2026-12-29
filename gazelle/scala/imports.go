package scala

import (
	"maps"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

const rootPackage = "_root_"

type selector struct{ name, bound string }

type importer struct {
	path      []string
	selectors []selector
	wildcard  bool
	closed    bool
}

func treeImports(tree *treesitter.Tree, enclosing []string) ([]string, map[string][]common.ImportOrigin) {
	origins := make(map[string][]common.ImportOrigin)
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if kind := tree.Type(n); kind != "import_declaration" && kind != "export_declaration" {
			return true
		}
		for i, imp := range importers(tree, n) {
			add := func(path []string, onDemand bool) {
				path, origin, imported := locate(tree, n, i, path)
				name := normalizeImport(strings.Join(path, "."), onDemand)
				if !imported || name == "" {
					return
				}
				if !origin.Rooted {
					origin.Packages = enclosing
				}
				origins[name] = common.MergeOrigins(origins[name], origin)
			}
			for _, sel := range imp.selectors {
				add(member(imp.path, sel.name), false)
			}
			if imp.wildcard {
				add(imp.path, true)
			}
		}
		return false
	})
	return slices.Sorted(maps.Keys(origins)), origins
}

func member(path []string, names ...string) []string { return slices.Concat(path, names) }

func importers(tree *treesitter.Tree, declaration *treesitter.Node) []importer {
	if declaration.HasErrorOrMissing() || truncated(declaration) {
		return nil
	}
	out := []importer{{}}
	for _, c := range declaration.Children() {
		current := &out[len(out)-1]
		switch tree.Type(c) {
		case ",":
			out = append(out, importer{})
		case "identifier":
			current.path = append(current.path, identifier(tree, c))
		case "namespace_selectors":
			current.closed = true
			for _, sel := range c.Children() {
				current.selectMember(tree, sel)
			}
		case "as_renamed_identifier", "arrow_renamed_identifier", "namespace_wildcard", "type_identifier", "generic_type":
			current.closed = true
			current.selectMember(tree, c)
		}
	}
	for i := range out {
		if imp := &out[i]; len(imp.path) > 0 && !imp.closed {
			last := imp.path[len(imp.path)-1]
			imp.path = imp.path[:len(imp.path)-1]
			imp.selectors = []selector{{name: last, bound: last}}
		}
	}
	return out
}

func (imp *importer) selectMember(tree *treesitter.Tree, n *treesitter.Node) {
	switch tree.Type(n) {
	case "identifier":
		name := identifier(tree, n)
		imp.selectors = append(imp.selectors, selector{name: name, bound: name})
	case "as_renamed_identifier", "arrow_renamed_identifier":
		if tree.FirstChild(n, "wildcard") != nil {
			return
		}
		if names := identifiers(tree, n); len(names) > 0 {
			imp.selectors = append(imp.selectors, selector{name: names[0], bound: names[len(names)-1]})
		}
	case "namespace_wildcard", "type_identifier", "generic_type":
		imp.wildcard = true
	}
}

func locate(tree *treesitter.Tree, declaration *treesitter.Node, index int, path []string) ([]string, common.ImportOrigin, bool) {
	if len(path) == 0 || slices.Contains(path, "this") {
		return nil, common.ImportOrigin{}, false
	}
	if path[0] == rootPackage {
		return path[1:], common.ImportOrigin{Rooted: true}, true
	}
	root := path[0]
	through := func(from *treesitter.Node, imports []importer) ([]string, common.ImportOrigin, bool, bool) {
		for i, imp := range slices.Backward(imports) {
			for _, sel := range imp.selectors {
				if sel.bound == root {
					full, origin, imported := locate(tree, from, i, member(imp.path, sel.name))
					origin.Through = normalizeImport(strings.Join(full, "."), false)
					return member(full, path[1:]...), origin, imported, true
				}
			}
		}
		return nil, common.ImportOrigin{}, false, false
	}
	if full, origin, imported, found := through(declaration, importers(tree, declaration)[:index]); found {
		return full, origin, imported
	}
	for scope := declaration.Parent(); scope != nil; scope = scope.Parent() {
		if slices.Contains(boundIn(tree, scope), root) {
			return nil, common.ImportOrigin{}, false
		}
		for _, sibling := range slices.Backward(scope.Children()) {
			if tree.Type(sibling) != "import_declaration" || sibling.StartByte() >= declaration.StartByte() {
				continue
			}
			if full, origin, imported, found := through(sibling, importers(tree, sibling)); found {
				return full, origin, imported
			}
		}
	}
	return path, common.ImportOrigin{}, true
}

func boundIn(tree *treesitter.Tree, scope *treesitter.Node) []string {
	var names []string
	switch tree.Type(scope) {
	case "case_clause":
		names = patternNames(tree, firstNamed(tree, scope))
	case "lambda_expression":
		if first := firstNamed(tree, scope); first != nil && tree.Type(first) == "identifier" {
			names = []string{identifier(tree, first)}
		}
	}
	for _, c := range scope.Children() {
		switch tree.Type(c) {
		case "parameters", "class_parameters", "bindings":
			for _, parameter := range c.Children() {
				if name := defName(tree, parameter); name != "" {
					names = append(names, name)
				}
			}
		case "enumerators":
			for _, enumerator := range c.Children() {
				names = append(names, patternNames(tree, firstNamed(tree, enumerator))...)
			}
		case "self_type", "package_object":
			names = append(names, defName(tree, c))
		default:
			names = append(names, defined(tree, c)...)
		}
	}
	return names
}

func defined(tree *treesitter.Tree, n *treesitter.Node) []string {
	switch tree.Type(n) {
	case "val_definition", "var_definition":
		pattern := firstNamed(tree, n)
		switch {
		case pattern == nil:
			return nil
		case tree.Type(pattern) == "identifier":
			return []string{identifier(tree, pattern)}
		case tree.Type(pattern) == "identifiers":
			return identifiers(tree, pattern)
		}
		return patternNames(tree, pattern)
	case "val_declaration", "var_declaration":
		return identifiers(tree, n)
	case "type_definition":
		if id := tree.FirstChild(n, "type_identifier"); id != nil {
			return []string{identifier(tree, id)}
		}
	case "class_definition", "object_definition", "trait_definition", "enum_definition", "function_definition", "function_declaration", "given_definition":
		if name := defName(tree, n); name != "" {
			return []string{name}
		}
	}
	return nil
}

func treeDefinitions(tree *treesitter.Tree, root *treesitter.Node) []string {
	set := make(map[string]bool)
	var visit func(scope *treesitter.Node)
	visit = func(scope *treesitter.Node) {
		for _, n := range scope.Children() {
			switch tree.Type(n) {
			case "package_clause":
				if body := tree.FirstChild(n, "template_body"); body != nil {
					visit(body)
				}
			case "extension_definition":
				visit(n)
			default:
				for _, name := range defined(tree, n) {
					set[name] = true
				}
			}
		}
	}
	visit(root)
	return slices.Sorted(maps.Keys(set))
}

func patternNames(tree *treesitter.Tree, pattern *treesitter.Node) []string {
	var names []string
	if pattern == nil {
		return nil
	}
	tree.Walk(pattern, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "stable_identifier", "stable_type_identifier":
			return false
		case "identifier":
			name := identifier(tree, n)
			if first, _ := utf8.DecodeRuneInString(name); !unicode.IsUpper(first) {
				names = append(names, name)
			}
		}
		return true
	})
	return names
}

func firstNamed(tree *treesitter.Tree, n *treesitter.Node) *treesitter.Node {
	for _, c := range n.Children() {
		kind := tree.Type(c)
		if c.IsNamed() && !strings.Contains(kind, "comment") && kind != "modifiers" && kind != "annotation" {
			return c
		}
	}
	return nil
}

func identifiers(tree *treesitter.Tree, n *treesitter.Node) []string {
	var names []string
	for _, c := range n.Children() {
		if tree.Type(c) == "identifier" {
			names = append(names, identifier(tree, c))
		}
	}
	return names
}

func identifier(tree *treesitter.Tree, n *treesitter.Node) string {
	return strings.Trim(tree.Text(n), "`")
}
