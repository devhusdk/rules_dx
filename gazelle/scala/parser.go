package scala

import (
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
	clauses, err := treePackage(tree)
	pkg := strings.Join(clauses, ".")
	class, launchable := treeMainClass(tree)
	if class != "" {
		class = common.JoinDot(pkg, class)
	}
	enclosing := enclosingPackages(clauses)
	imports, origins := treeImports(tree, enclosing)
	src := common.ParsedSource{Package: pkg, PackageErr: err, Main: class != "", MainClass: class, Launchable: launchable, Imports: imports, Origins: origins}
	if tree.Root == nil {
		return src
	}
	src.Definitions = treeDefinitions(tree, tree.Root)
	names := tree.FreeNames([]string{"identifier", "type_identifier"}, []string{"package_clause", "import_declaration"}, []string{"class_definition", "object_definition", "trait_definition", "enum_definition", "function_definition", "class_parameter", "parameter", "_type_parameter"})
	src.Unqualified = common.UnqualifiedNames(enclosing, names, imports)
	src.AddQualifiedClasses(tree, "field_expression", "stable_type_identifier")
	src.TestCases = common.HasTestCases(tree, "extends_clause")
	src.Benchmarks = common.HasBenchmarks(tree, src.Imports)
	src.TestClasses = testClasses(tree)
	src.TestHelper = onlyAbstract(tree) || src.OnlyProgram()
	if object := onlyPackageObject(tree); object != nil && err == nil {
		inside := src
		inside.Package = common.JoinDot(pkg, defName(tree, object))
		inside.Definitions = nil
		if body := tree.FirstChild(object, "template_body"); body != nil {
			inside.Definitions = treeDefinitions(tree, body)
		}
		src.PackageObject = &inside
	}
	return src
}

func onlyAbstract(tree *treesitter.Tree) bool {
	abstract := false
	for _, n := range tree.Root.Children() {
		switch tree.Type(n) {
		case "trait_definition":
			abstract = true
		case "class_definition":
			modifiers := tree.FirstChild(n, "modifiers")
			if modifiers == nil || tree.FirstChild(modifiers, "abstract") == nil {
				return false
			}
			abstract = true
		case "object_definition":
			return false
		}
	}
	return abstract
}

func testClasses(tree *treesitter.Tree) []string {
	var names []string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if kind := tree.Type(n); kind != "class_definition" && kind != "object_definition" {
			return true
		}
		if ext := tree.FirstChild(n, "extends_clause"); ext != nil && !onlyApp(tree, ext) {
			names = append(names, defName(tree, n))
		}
		return false
	})
	return names
}

func onlyPackageObject(tree *treesitter.Tree) *treesitter.Node {
	var object *treesitter.Node
	for _, n := range tree.Root.Children() {
		kind := tree.Type(n)
		switch {
		case kind == "package_object" && object == nil:
			object = n
		case !n.IsNamed() || strings.Contains(kind, "comment") || kind == "import_declaration":
		case kind == "package_clause" && tree.FirstChild(n, "template_body") == nil:
		default:
			return nil
		}
	}
	return object
}

func enclosingPackages(clauses []string) []string {
	var packages []string
	for i := len(clauses); i > 0; i-- {
		packages = append(packages, strings.Join(clauses[:i], "."))
	}
	return packages
}

func truncated(n *treesitter.Node) bool {
	next := n.NextSibling()
	return next != nil && next.IsError() && next.StartByte() <= n.EndByte()+1
}

func treePackage(tree *treesitter.Tree) ([]string, error) {
	if tree.Root == nil {
		return nil, nil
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
		return nil, nil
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
	for _, c := range all {
		if !consumed[c] {
			return nil, errSeparatePackage(strings.Join(parts, "."), clauseName(tree, c))
		}
	}
	return parts, nil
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
	return slices.ContainsFunc(ext.Children(), func(parent *treesitter.Node) bool { return isApp(tree, parent) })
}

func onlyApp(tree *treesitter.Tree, ext *treesitter.Node) bool {
	return !slices.ContainsFunc(ext.Children(), func(parent *treesitter.Node) bool { return parent.IsNamed() && !isApp(tree, parent) })
}

var appTraits = map[string][]string{
	"scala":       {"App"},
	"cats.effect": {"IOApp", "IOApp.Simple", "ResourceApp", "ResourceApp.Simple", "ResourceApp.Forever"},
	"zio":         {"ZIOAppDefault"},
}

func isApp(tree *treesitter.Tree, parent *treesitter.Node) bool {
	kind := tree.Type(parent)
	if kind != "type_identifier" && kind != "stable_type_identifier" {
		return false
	}
	written := strings.TrimPrefix(named(tree, parent), "_root_.")
	for pkg, traits := range appTraits {
		if slices.Contains(traits, strings.TrimPrefix(written, pkg+".")) {
			return true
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
