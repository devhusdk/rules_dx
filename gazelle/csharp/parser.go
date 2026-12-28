package csharp

import (
	"bytes"
	"maps"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/c_sharp"
)

var grammar = sync.OnceValue(func() *ts.Language { return c_sharp.Language() })

func Parse(content []byte) common.ParsedSource {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	packages := treePackages(tree)
	imports, conditional, origins := treeImports(tree, content)
	first := ""
	if len(packages) > 0 {
		first = packages[0]
	}
	return common.ParsedSource{Package: first, Packages: packages, Main: treeDefinesMain(tree), Tests: treeHasTests(tree), Imports: imports, Conditional: conditional, Origins: origins, GlobalUsings: onlyGlobalUsings(tree)}
}

func onlyGlobalUsings(tree *treesitter.Tree) bool {
	found := false
	for _, n := range tree.Root.Children() {
		switch kind := tree.Type(n); {
		case kind == "using_directive" && tree.FirstChild(n, "global") != nil:
			found = true
		case kind == "comment" || strings.HasPrefix(kind, "preproc_"):
		default:
			return false
		}
	}
	return found
}

func insideIf(before []byte) bool {
	depth := 0
	for line := range bytes.Lines(before) {
		if m := conditionRe.FindSubmatch(line); m != nil {
			if string(m[1]) == "if" {
				depth++
			} else {
				depth--
			}
		}
	}
	return depth > 0
}

type namespaceSpan struct {
	start, end uint32
	name       string
}

func namespaceName(tree *treesitter.Tree, n *treesitter.Node) string {
	for _, k := range n.Children() {
		if kind := tree.Type(k); kind == "identifier" || kind == "qualified_name" {
			return plainName(tree, k)
		}
	}
	return ""
}

func namespaceSpans(tree *treesitter.Tree, content []byte) []namespaceSpan {
	var spans []namespaceSpan
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "namespace_declaration":
			spans = append(spans, namespaceSpan{start: n.StartByte(), end: n.EndByte(), name: namespaceName(tree, n)})
		case "file_scoped_namespace_declaration":
			spans = append(spans, namespaceSpan{start: n.StartByte(), end: uint32(len(content)), name: namespaceName(tree, n)})
		case "block", "class_declaration", "struct_declaration":
			return false
		}
		return true
	})
	return spans
}

func enclosingAt(spans []namespaceSpan, at uint32) []string {
	full := ""
	for _, span := range spans {
		if span.start <= at && at < span.end {
			full = common.JoinDot(full, span.name)
		}
	}
	var enclosing []string
	for full != "" {
		enclosing = append(enclosing, full)
		full = full[:max(strings.LastIndexByte(full, '.'), 0)]
	}
	return enclosing
}

func treeImports(tree *treesitter.Tree, content []byte) ([]string, map[string]bool, map[string][]common.ImportOrigin) {
	set := make(map[string]bool)
	origins := make(map[string][]common.ImportOrigin)
	spans := namespaceSpans(tree, content)
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "using_directive":
			target := n.Children()
			inside := insideIf(content[:n.StartByte()])
			isType := false
			for i, c := range target {
				switch tree.Type(c) {
				case "static":
					isType = true
				case "=":
					isType = true
					target = target[i+1:]
				}
			}
			enclosing := enclosingAt(spans, n.StartByte())
			for _, c := range target {
				origin := common.ImportOrigin{Packages: enclosing}
				if len(enclosing) == 0 || strings.HasPrefix(tree.Text(c), "global::") {
					origin = common.ImportOrigin{Rooted: true}
				}
				for _, name := range targetNames(tree, c) {
					if isType {
						name = foldTypeTarget(name)
					}
					conditional, seen := set[name]
					set[name] = inside && strings.HasPrefix(name, "System.") && (conditional || !seen)
					origins[name] = common.MergeOrigins(origins[name], origin)
				}
			}
			return false
		case "block", "class_declaration", "struct_declaration", "method_declaration":
			return false
		}
		return true
	})
	names := slices.Sorted(maps.Keys(set))
	maps.DeleteFunc(set, func(_ string, conditional bool) bool { return !conditional })
	return names, set, origins
}

var conditionRe = regexp.MustCompile(`^\s*#\s*(if|endif)\b`)

func isName(tree *treesitter.Tree, n *treesitter.Node) bool {
	switch tree.Type(n) {
	case "identifier", "qualified_name", "alias_qualified_name", "generic_name":
		return true
	}
	return false
}

func plainName(tree *treesitter.Tree, n *treesitter.Node) string {
	var b strings.Builder
	tree.Walk(n, func(c *treesitter.Node) bool {
		switch tree.Type(c) {
		case "comment", "type_argument_list":
			return false
		case "alias_qualified_name":
			b.WriteString(plainName(tree, c.Child(c.ChildCount()-1)))
			return false
		}
		if c.ChildCount() == 0 {
			b.WriteString(strings.TrimPrefix(tree.Text(c), "@"))
		}
		return true
	})
	return b.String()
}

func targetNames(tree *treesitter.Tree, target *treesitter.Node) []string {
	var names []string
	var visit func(n *treesitter.Node, inName bool)
	visit = func(n *treesitter.Node, inName bool) {
		name := isName(tree, n)
		if name && !inName {
			if full := plainName(tree, n); n == target || strings.Contains(full, ".") {
				names = append(names, full)
			}
		}
		inName = name || inName && tree.Type(n) != "type_argument_list"
		for _, c := range n.Children() {
			visit(c, inName)
		}
	}
	visit(target, false)
	return names
}

func treePackages(tree *treesitter.Tree) []string {
	var names []string
	collectNamespaces(tree, tree.Root, "", &names)
	seen := make(map[string]bool, len(names))
	return slices.DeleteFunc(names, func(name string) bool {
		again := seen[name]
		seen[name] = true
		return again
	})
}

func collectNamespaces(tree *treesitter.Tree, n *treesitter.Node, prefix string, names *[]string) (declaresTypes bool) {
	if n == nil {
		return false
	}
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "namespace_declaration", "file_scoped_namespace_declaration":
			full := prefix
			for _, k := range c.Children() {
				if kind := tree.Type(k); kind == "identifier" || kind == "qualified_name" {
					full = plainName(tree, k)
					if prefix != "" {
						full = prefix + "." + full
					}
					break
				}
			}
			before := len(*names)
			direct := collectNamespaces(tree, c, full, names)
			if full != "" && (direct || len(*names) == before) {
				*names = append(*names, full)
			}
		case "class_declaration", "struct_declaration", "interface_declaration", "enum_declaration",
			"record_declaration", "record_struct_declaration", "delegate_declaration":
			declaresTypes = true
		case "block", "method_declaration":
		default:
			if collectNamespaces(tree, c, prefix, names) {
				declaresTypes = true
			}
		}
	}
	return declaresTypes
}

func treeDefinesMain(tree *treesitter.Tree) bool {
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if found {
			return false
		}
		switch tree.Type(n) {
		case "global_statement":
			found = tree.Text(n) != ";"
			return false
		case "class_declaration", "struct_declaration", "interface_declaration", "record_declaration", "record_struct_declaration":
			return tree.FirstChild(n, "type_parameter_list") == nil
		case "method_declaration":
			found = isEntryPoint(tree, n)
			return false
		case "block":
			return false
		}
		return true
	})
	return found
}

var testAttributes = map[string]bool{
	"Test": true, "TestCase": true, "TestCaseSource": true, "TestMethod": true, "DataTestMethod": true,
}

func treeHasTests(tree *treesitter.Tree) bool {
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "method_declaration":
			found = found || slices.ContainsFunc(n.Children(), func(c *treesitter.Node) bool { return isTestAttribute(tree, c) })
			return false
		case "block":
			return false
		}
		return !found
	})
	return found
}

func isTestAttribute(tree *treesitter.Tree, list *treesitter.Node) bool {
	if tree.Type(list) != "attribute_list" {
		return false
	}
	return slices.ContainsFunc(list.Children(), func(attribute *treesitter.Node) bool {
		if tree.Type(attribute) != "attribute" {
			return false
		}
		i := slices.IndexFunc(attribute.Children(), func(c *treesitter.Node) bool { return isName(tree, c) })
		if i < 0 {
			return false
		}
		full := plainName(tree, attribute.Child(i))
		name := strings.TrimSuffix(full[strings.LastIndexByte(full, '.')+1:], "Attribute")
		return testAttributes[name] || strings.HasSuffix(name, "Fact") || strings.HasSuffix(name, "Theory")
	})
}

var (
	mainParametersRe = regexp.MustCompile(`^\((?:(?:params)?(?:string|(?:System\.)?String)\[\]\??@?\w+)?\)$`)
	mainResultRe     = regexp.MustCompile(`^(?:void|int|(?:[\w.:]+[.:])?Task(?:<int>)?)$`)
)

func isEntryPoint(tree *treesitter.Tree, method *treesitter.Node) bool {
	var name, result, parameters string
	hasBody := false
	children := method.Children()
	for i, c := range children {
		switch tree.Type(c) {
		case "identifier":
			name = strings.TrimPrefix(tree.Text(c), "@")
			if i > 0 {
				result = compact(tree, children[i-1])
			}
		case "type_parameter_list":
			return false
		case "parameter_list":
			parameters = compact(tree, c)
		case "block", "arrow_expression_clause":
			hasBody = true
		}
	}
	return hasBody && name == "Main" && hasModifier(tree, method, "static") &&
		mainResultRe.MatchString(result) && mainParametersRe.MatchString(parameters)
}

func compact(tree *treesitter.Tree, n *treesitter.Node) string {
	return strings.Join(strings.Fields(tree.Dotted(n)), "")
}

func hasModifier(tree *treesitter.Tree, n *treesitter.Node, name string) bool {
	return slices.ContainsFunc(n.Children(), func(c *treesitter.Node) bool {
		return tree.Type(c) == "modifier" && tree.Text(c) == name
	})
}

func foldTypeTarget(dotted string) string {
	if IsStdLib(dotted) {
		return dotted
	}
	if i := strings.LastIndexByte(dotted, '.'); i >= 0 && IsStdLib(dotted[:i]) {
		return dotted[:i]
	}
	return dotted
}

func namespaceCandidates(name string) []string {
	i := strings.LastIndexByte(name, '.')
	if i <= 0 {
		return nil
	}
	return []string{name[:i]}
}
