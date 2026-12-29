package java

import (
	"fmt"
	"maps"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/java"
)

var grammar = sync.OnceValue(func() *ts.Language { return java.Language() })

func Parse(content []byte) common.ParsedSource {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	pkg, err := treePackage(tree)
	class, main, launchable := treeMainClass(tree)
	if class != "" && pkg != "" {
		class = pkg + "." + class
	}
	src := common.ParsedSource{Package: pkg, PackageErr: err, Main: main, MainClass: class, Launchable: launchable, Imports: treeImports(tree)}
	if tree.Root != nil && pkg != "" {
		names := tree.FreeNames([]string{"identifier", "type_identifier"}, []string{"package_declaration", "import_declaration", "scoped_identifier", "scoped_type_identifier"}, append([]string{"type_parameter"}, typeKinds...))
		src.Unqualified = common.UnqualifiedNames([]string{pkg}, slices.DeleteFunc(append(names, outerClasses(tree)...), common.StartsLower), src.Imports)
	}
	src.AddQualifiedClasses(tree, "field_access", "scoped_identifier", "scoped_type_identifier")
	src.TestCases = common.HasTestCases(tree, "superclass")
	src.Benchmarks = common.HasBenchmarks(tree, src.Imports)
	src.TestClasses = testClasses(tree)
	src.Scans = common.SpringScans(tree, pkg, src.Imports)
	src.TestHelper = onlyAbstract(tree) || src.OnlyProgram()
	src.Definitions = definitions(tree)
	return src
}

func outerClasses(tree *treesitter.Tree) []string {
	outer := make(map[string]bool)
	declared := make(map[string]bool)
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		kind := tree.Type(n)
		if name := tree.FirstChild(n, "identifier"); name != nil && slices.Contains(typeKinds, kind) {
			declared[tree.Text(name)] = true
		}
		if kind != "scoped_type_identifier" {
			return true
		}
		first, _, _ := strings.Cut(tree.Text(n), ".")
		outer[first] = true
		return false
	})
	maps.DeleteFunc(outer, func(name string, _ bool) bool { return declared[name] })
	return slices.Sorted(maps.Keys(outer))
}

func definitions(tree *treesitter.Tree) []string {
	if tree.Root == nil {
		return nil
	}
	var names []string
	for _, n := range tree.Root.Children() {
		if name := tree.FirstChild(n, "identifier"); name != nil && slices.Contains(typeKinds, tree.Type(n)) {
			names = append(names, tree.Text(name))
		}
	}
	return names
}

var typeKinds = []string{"class_declaration", "interface_declaration", "enum_declaration", "record_declaration", "annotation_type_declaration"}

func onlyAbstract(tree *treesitter.Tree) bool {
	if tree.Root == nil {
		return false
	}
	types := 0
	for _, n := range tree.Root.Children() {
		if kind := tree.Type(n); slices.Contains(typeKinds, kind) {
			if kind == "class_declaration" && !hasModifier(tree, n, "abstract") && !namedAbstractWithoutTests(tree, n) {
				return false
			}
			types++
		}
	}
	return types > 0
}

func testClasses(tree *treesitter.Tree) []string {
	if tree.Root == nil {
		return nil
	}
	var names []string
	for _, n := range tree.Root.Children() {
		if kind := tree.Type(n); kind != "class_declaration" && kind != "record_declaration" || hasModifier(tree, n, "abstract") {
			continue
		}
		if name := tree.FirstChild(n, "identifier"); name != nil && common.MayHoldTests(tree, n, "superclass", "super_interfaces") {
			names = append(names, tree.Text(name))
		}
	}
	return names
}

func namedAbstractWithoutTests(tree *treesitter.Tree, class *treesitter.Node) bool {
	name := tree.FirstChild(class, "identifier")
	if name == nil || !strings.HasPrefix(tree.Text(name), "Abstract") {
		return false
	}
	body := tree.FirstChild(class, "class_body")
	return body == nil || !slices.ContainsFunc(body.Children(), func(member *treesitter.Node) bool { return isTestMethod(tree, member) })
}

func isTestMethod(tree *treesitter.Tree, member *treesitter.Node) bool {
	if tree.Type(member) != "method_declaration" {
		return false
	}
	if name := tree.FirstChild(member, "identifier"); name != nil && strings.HasPrefix(tree.Text(name), "test") {
		return true
	}
	modifiers := tree.FirstChild(member, "modifiers")
	return modifiers != nil && slices.ContainsFunc(modifiers.Children(), func(m *treesitter.Node) bool {
		if kind := tree.Type(m); kind != "marker_annotation" && kind != "annotation" {
			return false
		}
		name := tree.FirstChild(m, "identifier")
		return name != nil && strings.Contains(tree.Text(name), "Test")
	})
}

func treeImports(tree *treesitter.Tree) []string {
	set := make(map[string]struct{})
	if tree.Root != nil {
		for _, decl := range tree.Root.Children() {
			if tree.Type(decl) != "import_declaration" {
				continue
			}
			var dotted string
			var static, onDemand bool
			for _, c := range decl.Children() {
				switch tree.Type(c) {
				case "identifier", "scoped_identifier":
					dotted = tree.Dotted(c)
				case "asterisk":
					onDemand = true
				case "static":
					static = true
				}
			}
			if id := importIdentity(dotted, static, onDemand); id != "" {
				set[id] = struct{}{}
			}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func treePackage(tree *treesitter.Tree) (string, error) {
	var names []string
	if tree.Root != nil {
		for _, decl := range tree.Root.Children() {
			if tree.Type(decl) != "package_declaration" {
				continue
			}
			for _, c := range decl.Children() {
				if k := tree.Type(c); k == "identifier" || k == "scoped_identifier" {
					names = append(names, tree.Dotted(c))
				}
			}
		}
	}
	if len(names) > 1 {
		return "", fmt.Errorf("java: duplicate package clause %s", names[0])
	}
	if len(names) == 0 {
		return "", nil
	}
	return names[0], nil
}

type classScope struct {
	names        []string
	instantiable bool
}

func treeMainClass(tree *treesitter.Tree) (string, bool, []string) {
	var best, launchable []string
	found := false
	var visit func(n *treesitter.Node, scope classScope)
	visit = func(n *treesitter.Node, scope classScope) {
		switch kind := tree.Type(n); kind {
		case "class_declaration", "interface_declaration", "enum_declaration", "record_declaration":
			if name := tree.FirstChild(n, "identifier"); name != nil {
				nested := len(scope.names) > 0
				scope.names = append(slices.Clone(scope.names), tree.Text(name))
				scope.instantiable = kind == "class_declaration" && !hasModifier(tree, n, "abstract") &&
					(!nested || hasModifier(tree, n, "static")) && hasPlainConstructor(tree, n)
				if tree.FirstChild(n, "superclass") != nil || tree.FirstChild(n, "super_interfaces") != nil || tree.FirstChild(n, "extends_interfaces") != nil {
					launchable = append(launchable, strings.Join(scope.names, "$"))
				}
			}
		case "method_declaration":
			if isMainMethod(tree, n, scope.instantiable) {
				launchable = append(launchable, strings.Join(scope.names, "$"))
				if !found || len(scope.names) < len(best) {
					best, found = scope.names, true
				}
			}
			return
		}
		for _, c := range n.Children() {
			visit(c, scope)
		}
	}
	if tree.Root != nil {
		visit(tree.Root, classScope{instantiable: true})
	}
	return strings.Join(best, "$"), found, launchable
}

func hasModifier(tree *treesitter.Tree, n *treesitter.Node, modifier string) bool {
	modifiers := tree.FirstChild(n, "modifiers")
	return modifiers != nil && tree.FirstChild(modifiers, modifier) != nil
}

func hasPlainConstructor(tree *treesitter.Tree, class *treesitter.Node) bool {
	declared := false
	if body := tree.FirstChild(class, "class_body"); body != nil {
		for _, c := range body.Children() {
			if tree.Type(c) != "constructor_declaration" {
				continue
			}
			if len(parameters(tree, c)) == 0 && !hasModifier(tree, c, "private") {
				return true
			}
			declared = true
		}
	}
	return !declared
}

func parameters(tree *treesitter.Tree, method *treesitter.Node) []string {
	var params []string
	if list := tree.FirstChild(method, "formal_parameters"); list != nil {
		for _, c := range list.Children() {
			if kind := tree.Type(c); kind == "formal_parameter" || kind == "spread_parameter" {
				params = append(params, tree.Text(c))
			}
		}
	}
	return params
}

var stringArrayRe = regexp.MustCompile(`^[^<]*\bString\b[^<]*(\[|\.\.\.)`)

func isMainMethod(tree *treesitter.Tree, method *treesitter.Node, instantiable bool) bool {
	name := tree.FirstChild(method, "identifier")
	params := parameters(tree, method)
	return name != nil && tree.Text(name) == "main" &&
		tree.FirstChild(method, "void_type") != nil &&
		tree.FirstChild(method, "block") != nil &&
		!hasModifier(tree, method, "private") &&
		(instantiable || hasModifier(tree, method, "static")) &&
		(len(params) == 0 || len(params) == 1 && stringArrayRe.MatchString(params[0]))
}

func importIdentity(dotted string, static, onDemand bool) string {
	dotted = strings.TrimSpace(dotted)
	if !static {
		if onDemand && !IsStdLib(dotted) {
			return dotted + ".*"
		}
		return dotted
	}
	if IsStdLib(dotted) {
		return dotted
	}
	if onDemand {
		return dotted
	}
	i := strings.LastIndexByte(dotted, '.')
	if i < 0 {
		return ""
	}
	return dotted[:i]
}
