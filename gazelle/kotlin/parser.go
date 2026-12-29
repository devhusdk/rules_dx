package kotlin

import (
	"fmt"
	"maps"
	"regexp"
	"slices"
	"strings"
	"sync"
	"unicode"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/kotlin"
)

var grammar = sync.OnceValue(func() *ts.Language { return kotlin.Language() })

var definitionKinds = []string{"class_declaration", "object_declaration", "type_alias", "function_declaration", "property_declaration"}

func topLevel(tree *treesitter.Tree, kind string) []*treesitter.Node {
	var out []*treesitter.Node
	if tree.Root == nil {
		return nil
	}
	for _, c := range tree.Root.Children() {
		switch tree.Type(c) {
		case kind:
			out = append(out, c)
		case "import_list":
			for _, h := range c.Children() {
				if tree.Type(h) == kind {
					out = append(out, h)
				}
			}
		}
	}
	return out
}

func dotted(tree *treesitter.Tree, n *treesitter.Node) string {
	var segs []string
	for _, c := range n.Children() {
		if tree.Type(c) == "simple_identifier" {
			segs = append(segs, strings.Trim(tree.Dotted(c), "`"))
		}
	}
	return strings.Join(segs, ".")
}

func identifier(tree *treesitter.Tree, n *treesitter.Node) (string, bool) {
	for _, c := range n.Children() {
		if tree.Type(c) == "identifier" {
			return dotted(tree, c), true
		}
	}
	return "", false
}

func Parse(content []byte) common.ParsedSource {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	pkg, err := packageOf(tree)
	class, main, launchable := treeMainClass(tree)
	if class != "" {
		class = common.JoinDot(pkg, class)
	}
	facade, facadeName := fileFacade(tree)
	src := common.ParsedSource{Package: pkg, PackageErr: err, Main: main, MainClass: class, Launchable: launchable, Imports: treeImports(tree), API: treeAPI(tree, pkg, err), Facade: facade, FacadeName: facadeName, Definitions: definitions(tree)}
	if tree.Root != nil && pkg != "" {
		names := tree.FreeNames([]string{"simple_identifier", "type_identifier"}, []string{"package_header", "import_header"}, []string{"class_declaration", "object_declaration", "type_alias", "type_parameter"})
		names = append(slices.DeleteFunc(names, common.StartsLower), usedMembers(tree)...)
		src.Unqualified = common.UnqualifiedNames([]string{pkg}, names, src.Imports)
	}
	src.AddQualifiedClasses(tree, "navigation_expression", "user_type")
	src.Expects = expects(tree)
	src.TestCases = common.HasTestCases(tree, "delegation_specifier")
	src.Benchmarks = common.HasBenchmarks(tree, src.Imports)
	src.TestClasses = testClasses(tree)
	src.Scans = common.SpringScans(tree, pkg, src.Imports)
	src.TestHelper = onlyAbstract(tree) || src.OnlyProgram()
	return src
}

func definitions(tree *treesitter.Tree) []string {
	set := make(map[string]bool)
	for _, kind := range definitionKinds {
		for _, n := range topLevel(tree, kind) {
			if visibility(tree, n) == "private" {
				continue
			}
			if name := declarationName(tree, n); name != "" {
				set[name] = true
			}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func usedMembers(tree *treesitter.Tree) []string {
	used, variables := make(map[string]bool), make(map[string]bool)
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		kind := tree.Type(n)
		if kind == "package_header" || kind == "import_header" {
			return false
		}
		variable := kind == "variable_declaration" || kind == "parameter" || kind == "class_parameter"
		declares := variable || kind == "function_declaration" || kind == "enum_entry" || kind == "value_argument" && tree.FirstChild(n, "=") != nil
		for _, c := range n.Children() {
			name := strings.Trim(tree.Text(c), "`")
			switch {
			case tree.Type(c) != "simple_identifier":
				continue
			case !declares && common.StartsLower(name):
				used[name] = true
			case variable:
				variables[name] = true
			}
			declares, variable = false, false
		}
		return true
	})
	maps.DeleteFunc(used, func(name string, _ bool) bool { return variables[name] })
	return slices.Sorted(maps.Keys(used))
}

func onlyAbstract(tree *treesitter.Tree) bool {
	types := topLevel(tree, "class_declaration")
	return len(types) > 0 && len(topLevel(tree, "object_declaration")) == 0 && !slices.ContainsFunc(types, func(n *treesitter.Node) bool { return isConcrete(tree, n) })
}

func isConcrete(tree *treesitter.Tree, class *treesitter.Node) bool {
	if tree.FirstChild(class, "interface") != nil {
		return false
	}
	modifiers := tree.FirstChild(class, "modifiers")
	return modifiers == nil || !slices.ContainsFunc(modifiers.Children(), func(m *treesitter.Node) bool {
		return tree.Text(m) == "abstract" || tree.Text(m) == "sealed"
	})
}

func testClasses(tree *treesitter.Tree) []string {
	var names []string
	for _, n := range topLevel(tree, "class_declaration") {
		if isConcrete(tree, n) && common.MayHoldTests(tree, n, "delegation_specifier") {
			names = append(names, typeName(tree, n))
		}
	}
	return names
}

func expects(tree *treesitter.Tree) bool {
	return len(declaredAs(tree, "expect")) > 0
}

func declaredAs(tree *treesitter.Tree, keyword string) []string {
	var names []string
	for _, kind := range definitionKinds {
		for _, n := range topLevel(tree, kind) {
			modifiers := tree.FirstChild(n, "modifiers")
			if modifiers != nil && slices.ContainsFunc(modifiers.Children(), func(m *treesitter.Node) bool { return tree.Text(m) == keyword }) {
				names = append(names, declarationName(tree, n))
			}
		}
	}
	return names
}

func declarationName(tree *treesitter.Tree, n *treesitter.Node) string {
	if variable := tree.FirstChild(n, "variable_declaration"); variable != nil {
		n = variable
	}
	for _, c := range n.Children() {
		if leaf := tree.Type(c); leaf == "simple_identifier" || leaf == "type_identifier" {
			return strings.Trim(tree.Text(c), "`")
		}
	}
	return ""
}

func treeImports(tree *treesitter.Tree) []string {
	set := make(map[string]struct{})
	for _, h := range topLevel(tree, "import_header") {
		name, ok := identifier(tree, h)
		if !ok {
			continue
		}
		onDemand := false
		for _, c := range h.Children() {
			if tree.Type(c) == "wildcard_import" {
				onDemand = true
			}
		}
		if id := normalizeImport(name, onDemand); id != "" {
			set[id] = struct{}{}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func packageOf(tree *treesitter.Tree) (string, error) {
	var names []string
	if tree.Root == nil {
		return "", nil
	}
	for _, h := range topLevel(tree, "package_header") {
		if name, ok := identifier(tree, h); ok {
			names = append(names, name)
		}
	}
	for _, c := range tree.Root.Children() {
		if tree.Type(c) != "package_header" && startsWithPackage(tree, c) {
			names = append(names, "")
		}
	}
	if len(names) > 1 {
		return "", fmt.Errorf("kotlin: duplicate package clause %s", names[0])
	}
	if len(names) == 0 {
		return "", nil
	}
	return names[0], nil
}

func startsWithPackage(tree *treesitter.Tree, n *treesitter.Node) bool {
	for n.ChildCount() > 0 {
		n = n.Child(0)
	}
	return tree.Text(n) == "package"
}

func classNameRune(r rune) rune {
	if unicode.IsLetter(r) || unicode.IsDigit(r) {
		return r
	}
	return '_'
}

func fileClass(stem string) string {
	if stem == "" {
		return "_Kt"
	}
	name := []rune(strings.Map(classNameRune, stem))
	if name[0] != '_' && !unicode.IsLetter(name[0]) {
		return "_" + string(name) + "Kt"
	}
	name[0] = unicode.ToUpper(name[0])
	return string(name) + "Kt"
}

var jvmNameRe = regexp.MustCompile(`\bJvmName\s*\(\s*(?:name\s*=\s*)?"(\w+)"\s*\)`)

func jvmName(tree *treesitter.Tree, annotations []*treesitter.Node) (string, bool) {
	for _, a := range annotations {
		text := tree.Text(a)
		if m := jvmNameRe.FindStringSubmatch(text); m != nil {
			return m[1], true
		}
		if strings.Contains(text, "JvmName") {
			return "", false
		}
	}
	return "", true
}

func fileFacade(tree *treesitter.Tree) (bool, string) {
	name, known := jvmName(tree, topLevel(tree, "file_annotation"))
	members := len(topLevel(tree, "function_declaration")) + len(topLevel(tree, "property_declaration"))
	return known && members > 0, name
}

func treeMainClass(tree *treesitter.Tree) (string, bool, []string) {
	var best, launchable []string
	found := false
	file, known := jvmName(tree, topLevel(tree, "file_annotation"))
	add := func(names []string) {
		launchable = append(launchable, strings.Join(names, "$"))
		if !found || len(names) < len(best) {
			best, found = names, true
		}
	}
	var visit func(n *treesitter.Node, names []string, inObject bool)
	visit = func(n *treesitter.Node, names []string, inObject bool) {
		switch kind := tree.Type(n); kind {
		case "ERROR":
			return
		case "function_declaration":
			if isMain(tree, n) {
				if len(names) == 0 && known && visibility(tree, n) != "private" {
					if file != "" {
						names = []string{file}
					}
					add(names)
				} else if inObject && hasJvmStatic(tree, n) && isPublic(tree, n) && !isSuspend(tree, n) {
					add(names)
				}
			}
			return
		case "class_declaration", "object_declaration":
			names = append(slices.Clone(names), typeName(tree, n))
			inObject = kind == "object_declaration"
			if tree.FirstChild(n, "delegation_specifier") != nil {
				launchable = append(launchable, strings.Join(names, "$"))
			}
		case "companion_object":
			inObject = true
		}
		for _, c := range n.Children() {
			visit(c, names, inObject)
		}
	}
	if tree.Root != nil {
		visit(tree.Root, nil, false)
	}
	return strings.Join(best, "$"), found, launchable
}

var mainParametersRe = regexp.MustCompile(`^\((\w+:(kotlin\.)?Array<(out)?(kotlin\.)?String>,?|vararg\w+:(kotlin\.)?String,?)?\)$`)

func isMain(tree *treesitter.Tree, fn *treesitter.Node) bool {
	params := tree.FirstChild(fn, "function_value_parameters")
	if firstChildText(tree, fn, "simple_identifier") != "main" || params == nil ||
		tree.FirstChild(fn, "receiver_type") != nil || tree.FirstChild(fn, "type_parameters") != nil ||
		tree.FirstChild(fn, "function_body") == nil {
		return false
	}
	if modifiers := tree.FirstChild(fn, "modifiers"); modifiers != nil {
		if name, known := jvmName(tree, modifiers.Children()); !known || name != "" && name != "main" {
			return false
		}
	}
	if result := tree.Following(fn, ":"); result != nil && tree.Text(result) != "Unit" && tree.Text(result) != "kotlin.Unit" {
		return false
	}
	return mainParametersRe.MatchString(strings.Join(strings.Fields(tree.Text(params)), ""))
}

func isSuspend(tree *treesitter.Tree, fn *treesitter.Node) bool {
	modifiers := tree.FirstChild(fn, "modifiers")
	return modifiers != nil && slices.ContainsFunc(modifiers.Children(), func(m *treesitter.Node) bool { return tree.Text(m) == "suspend" })
}

func hasJvmStatic(tree *treesitter.Tree, fn *treesitter.Node) bool {
	for _, c := range fn.Children() {
		if tree.Type(c) != "modifiers" {
			continue
		}
		for _, a := range c.Children() {
			if tree.Type(a) != "annotation" {
				continue
			}
			last := ""
			tree.Walk(a, func(n *treesitter.Node) bool {
				if tree.Type(n) == "type_identifier" {
					last = tree.Text(n)
				}
				return true
			})
			if last == "JvmStatic" {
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
