package scala

import (
	"maps"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/scala"
)

var grammar = sync.OnceValue(func() *ts.Language { return scala.Language() })

func named(tree *treesitter.Tree, n *treesitter.Node) string {
	if n.ChildCount() == 0 {
		return strings.Trim(tree.Text(n), "`")
	}
	var segs []string
	for _, c := range n.Children() {
		if !c.IsNamed() || strings.Contains(tree.Type(c), "comment") {
			continue
		}
		segs = append(segs, named(tree, c))
	}
	return strings.Join(segs, ".")
}

func Parse(content []byte) common.ParsedSource {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	pkg, err := treePackage(tree)
	class, launchable := treeMainClass(tree)
	if class != "" {
		class = common.JoinDot(pkg, class)
	}
	return common.ParsedSource{Package: pkg, PackageErr: err, Main: class != "", MainClass: class, Launchable: launchable, Imports: treeImports(tree)}
}

func treeImports(tree *treesitter.Tree) []string {
	set := make(map[string]struct{})
	add := func(id string) {
		if id != "" {
			set[id] = struct{}{}
		}
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if tree.Type(n) != "import_declaration" {
			return true
		}
		if n.HasErrorOrMissing() || truncated(n) {
			return false
		}
		var group []*treesitter.Node
		flush := func() {
			importerIDs(tree, group, add)
			group = nil
		}
		for _, c := range n.Children() {
			switch tree.Type(c) {
			case ",":
				flush()
			case "identifier", "namespace_selectors", "namespace_wildcard", "as_renamed_identifier", "arrow_renamed_identifier", "type_identifier", "generic_type":
				group = append(group, c)
			}
		}
		flush()
		return false
	})
	return slices.Sorted(maps.Keys(set))
}

func truncated(n *treesitter.Node) bool {
	next := n.NextSibling()
	return next != nil && next.IsError() && next.StartByte() <= n.EndByte()+1
}

func importerIDs(tree *treesitter.Tree, group []*treesitter.Node, add func(string)) {
	var path []string
	var tail *treesitter.Node
	for _, c := range group {
		if tree.Type(c) == "identifier" {
			path = append(path, strings.Trim(tree.Text(c), "`"))
		} else {
			tail = c
		}
	}
	if len(path) > 0 && path[0] == "_root_" {
		path = path[1:]
	}
	pkg := strings.Join(path, ".")
	if tail == nil {
		add(normalizeImport(pkg, false))
		return
	}
	switch tree.Type(tail) {
	case "namespace_wildcard", "type_identifier", "generic_type":
		add(normalizeImport(pkg, true))
	case "as_renamed_identifier", "arrow_renamed_identifier":
		renamed(tree, pkg, tail, add)
	case "namespace_selectors":
		for _, sel := range tail.Children() {
			switch tree.Type(sel) {
			case "identifier":
				add(normalizeImport(common.JoinDot(pkg, strings.Trim(tree.Text(sel), "`")), false))
			case "as_renamed_identifier", "arrow_renamed_identifier":
				renamed(tree, pkg, sel, add)
			case "namespace_wildcard", "type_identifier", "generic_type":
				add(normalizeImport(pkg, true))
			}
		}
	}
}

func renamed(tree *treesitter.Tree, pkg string, n *treesitter.Node, add func(string)) {
	var first string
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "identifier":
			if first == "" {
				first = strings.Trim(tree.Text(c), "`")
			}
		case "wildcard":
			return
		}
	}
	add(normalizeImport(common.JoinDot(pkg, first), false))
}

func treePackage(tree *treesitter.Tree) (string, error) {
	if tree.Root == nil {
		return "", nil
	}
	total := 0
	var all []*treesitter.Node
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if tree.Type(n) == "package_clause" {
			total++
			all = append(all, n)
		}
		return true
	})
	if total == 0 {
		return "", nil
	}
	var parts []string
	consumed := map[*treesitter.Node]bool{}
	scope := tree.Root.Children()
	for len(scope) > 0 {
		c := scope[0]
		scope = scope[1:]
		if k := tree.Type(c); strings.Contains(k, "comment") || !c.IsNamed() {
			continue
		}
		if tree.Type(c) != "package_clause" {
			break
		}
		consumed[c] = true
		parts = append(parts, clauseName(tree, c))
		if body := tree.FirstChild(c, "template_body"); body != nil {
			scope = body.Children()
		}
	}
	name := strings.Join(parts, ".")
	for _, c := range all {
		if !consumed[c] {
			return "", errSeparatePackage(name, clauseName(tree, c))
		}
	}
	return name, nil
}

func clauseName(tree *treesitter.Tree, clause *treesitter.Node) string {
	if id := tree.FirstChild(clause, "package_identifier"); id != nil {
		return named(tree, id)
	}
	return ""
}

type separatePackageError struct{ first, second string }

func (e *separatePackageError) Error() string {
	return "scala: separate package clauses " + e.first + ", " + e.second
}

func errSeparatePackage(first, second string) error {
	return &separatePackageError{first: first, second: second}
}

func treeMainClass(tree *treesitter.Tree) (string, []string) {
	main := ""
	var launchable []string
	add := func(name string, isMain, mayInherit bool) {
		if isMain && main == "" {
			main = name
		}
		if isMain || mayInherit {
			launchable = append(launchable, name)
		}
	}
	var visit func(scope *treesitter.Node, inObject bool)
	visit = func(scope *treesitter.Node, inObject bool) {
		for _, n := range scope.Children() {
			body := tree.FirstChild(n, "template_body")
			switch tree.Type(n) {
			case "package_clause":
				if body != nil {
					visit(body, false)
				}
			case "function_definition":
				if hasMainAnnotation(tree, n) {
					add(defName(tree, n), true, false)
				}
			case "object_definition":
				if !inObject {
					defines := body != nil && slices.ContainsFunc(body.Children(), func(m *treesitter.Node) bool {
						return tree.Type(m) == "function_definition" && isMainDef(tree, m)
					})
					add(defName(tree, n), defines || extendsApp(tree, n), tree.FirstChild(n, "extends_clause") != nil)
				}
				if body != nil {
					visit(body, true)
				}
			}
		}
	}
	if tree.Root != nil {
		visit(tree.Root, false)
	}
	return main, launchable
}

func defName(tree *treesitter.Tree, n *treesitter.Node) string {
	if id := tree.FirstChild(n, "identifier"); id != nil {
		return strings.Trim(tree.Text(id), "`")
	}
	return ""
}

func hasMainAnnotation(tree *treesitter.Tree, fn *treesitter.Node) bool {
	return slices.ContainsFunc(fn.Children(), func(a *treesitter.Node) bool {
		if tree.Type(a) != "annotation" {
			return false
		}
		t := tree.FirstChild(a, "type_identifier")
		return t != nil && tree.Text(t) == "main"
	})
}

func isPublic(tree *treesitter.Tree, fn *treesitter.Node) bool {
	modifiers := tree.FirstChild(fn, "modifiers")
	return modifiers == nil || tree.FirstChild(modifiers, "access_modifier") == nil
}

func returnsUnit(tree *treesitter.Tree, fn *treesitter.Node) bool {
	result := tree.Following(fn, ":")
	return result == nil || slices.Contains([]string{"Unit", "scala.Unit"}, tree.Text(result))
}

func isMainDef(tree *treesitter.Tree, fn *treesitter.Node) bool {
	params := tree.FirstChild(fn, "parameters")
	if params == nil || defName(tree, fn) != "main" || !isPublic(tree, fn) || !returnsUnit(tree, fn) {
		return false
	}
	var ps []*treesitter.Node
	for _, c := range params.Children() {
		if tree.Type(c) == "parameter" {
			ps = append(ps, c)
		}
	}
	if len(ps) != 1 {
		return false
	}
	_, typ, ok := strings.Cut(tree.Text(ps[0]), ":")
	return ok && strings.Join(strings.Fields(typ), "") == "Array[String]"
}

func extendsApp(tree *treesitter.Tree, obj *treesitter.Node) bool {
	ext := tree.FirstChild(obj, "extends_clause")
	if ext == nil {
		return false
	}
	for _, c := range ext.Children() {
		if k := tree.Type(c); k == "type_identifier" || k == "stable_type_identifier" {
			switch named(tree, c) {
			case "App", "scala.App", "_root_.scala.App":
				return true
			}
		}
	}
	return false
}

func normalizeImport(dotted string, onDemand bool) string {
	dotted = strings.TrimSpace(dotted)
	if dotted == "" || !onDemand || IsStdLib(dotted) {
		return dotted
	}
	return dotted + ".*"
}
