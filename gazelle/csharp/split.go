package csharp

import (
	"fmt"
	"maps"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

const (
	indexer        = "this[]"
	operator       = "operator"
	targetTypedNew = "new()"
)

var impliedNames = map[string][]string{
	"assignment_expression":               {operator},
	"await_expression":                    {"GetAwaiter"},
	"binary_expression":                   {operator},
	"bracketed_argument_list":             {indexer},
	"collection_expression":               {"Add"},
	"element_binding_expression":          {indexer},
	"fixed_statement":                     {"GetPinnableReference"},
	"foreach_statement":                   {"GetEnumerator", "GetAsyncEnumerator", "Deconstruct"},
	"implicit_object_creation_expression": {targetTypedNew},
	"initializer_expression":              {"Add"},
	"list_pattern":                        {"Count", "Length", "Slice", indexer},
	"postfix_unary_expression":            {operator},
	"prefix_unary_expression":             {operator},
	"positional_pattern_clause":           {"Deconstruct"},
	"query_expression":                    {"Cast", "GroupBy", "GroupJoin", "Join", "OrderBy", "OrderByDescending", "Select", "SelectMany", "ThenBy", "ThenByDescending", "Where"},
	"range_expression":                    {"Count", "Length", "Slice"},
	"tuple_expression":                    {"Deconstruct"},
	"tuple_pattern":                       {"Deconstruct"},
	"using_statement":                     {"Dispose", "DisposeAsync"},
}

type internalMember struct {
	what string
	fix  string
	uses []string
}

type declaredType struct {
	name       string
	public     bool
	partial    bool
	extensions []string
	internals  []internalMember
}

type sourceFacts struct {
	types       map[string]declaredType
	names       map[string]bool
	mentions    map[string]bool
	aliases     []string
	globalUsing bool
	broken      bool
}

func treeFacts(tree *treesitter.Tree) sourceFacts {
	facts := sourceFacts{types: make(map[string]declaredType), names: make(map[string]bool), mentions: make(map[string]bool), broken: tree.HasError}
	facts.addTypes(tree)
	facts.addNames(tree, tree.Root)
	facts.addMentions(tree)
	return facts
}

func (f *sourceFacts) addTypes(tree *treesitter.Tree) {
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch kind := tree.Type(n); {
		case kind == "global_statement":
			if _, declared := f.types["Program"]; !declared {
				f.types["Program"] = declaredType{name: "Program", partial: true}
			}
			return false
		case isTypeDeclaration(kind):
			if name := declaredName(tree, n); name != nil && !hasModifier(tree, n, "file") {
				t := declaredType{
					name:       identifier(tree, name),
					public:     hasModifier(tree, n, "public"),
					partial:    hasModifier(tree, n, "partial"),
					extensions: extensionMembers(tree, n),
					internals:  internalMembers(tree, n, nil),
				}
				key := typeKey(tree, n, t.name)
				f.types[key] = f.types[key].merge(t)
			}
			return false
		case kind == "using_directive":
			f.globalUsing = f.globalUsing || tree.FirstChild(n, "global") != nil
			if tree.FirstChild(n, "=") != nil {
				if alias := tree.FirstChild(n, "identifier"); alias != nil {
					f.aliases = append(f.aliases, identifier(tree, alias))
				}
			}
			return false
		}
		return true
	})
}

func isTypeDeclaration(kind string) bool {
	switch kind {
	case "class_declaration", "struct_declaration", "interface_declaration", "enum_declaration",
		"record_declaration", "record_struct_declaration", "delegate_declaration":
		return true
	}
	return false
}

func typeKey(tree *treesitter.Tree, n *treesitter.Node, name string) string {
	parameters := tree.FirstChild(n, "type_parameter_list")
	if parameters == nil {
		return name
	}
	arity := 0
	for _, c := range parameters.Children() {
		if tree.Type(c) == "type_parameter" {
			arity++
		}
	}
	return fmt.Sprintf("%s`%d", name, arity)
}

func (t declaredType) merge(part declaredType) declaredType {
	part.public = part.public || t.public
	part.partial = part.partial || t.partial
	part.extensions = append(slices.Clone(t.extensions), part.extensions...)
	part.internals = append(slices.Clone(t.internals), part.internals...)
	return part
}

func memberNames(tree *treesitter.Tree, n *treesitter.Node) []string {
	switch tree.Type(n) {
	case "indexer_declaration":
		return []string{indexer}
	case "operator_declaration":
		return []string{operator}
	}
	if name := declaredName(tree, n); name != nil {
		return []string{identifier(tree, name)}
	}
	var names []string
	if variables := tree.FirstChild(n, "variable_declaration"); variables != nil {
		for _, c := range variables.Children() {
			if tree.Type(c) != "variable_declarator" {
				continue
			}
			if name := tree.FirstChild(c, "identifier"); name != nil {
				names = append(names, identifier(tree, name))
			}
		}
	}
	return names
}

func assemblyOnly(tree *treesitter.Tree, n *treesitter.Node) bool {
	return hasModifier(tree, n, "internal") || hasModifier(tree, n, "private") && hasModifier(tree, n, "protected")
}

func internalMembers(tree *treesitter.Tree, n *treesitter.Node, member []string) []internalMember {
	var found []internalMember
	for _, c := range n.Children() {
		kind := tree.Type(c)
		if kind == "block" || kind == "arrow_expression_clause" {
			continue
		}
		names := member
		if strings.HasSuffix(kind, "_declaration") && kind != "accessor_declaration" {
			names = memberNames(tree, c)
		}
		if assemblyOnly(tree, c) {
			for _, name := range names {
				switch {
				case kind == "constructor_declaration":
					found = append(found, internalMember{what: "constructor of " + name + " in", fix: "the constructor", uses: []string{name, targetTypedNew}})
				case name == indexer:
					found = append(found, internalMember{what: "indexer of", fix: "the indexer", uses: []string{name}})
				default:
					found = append(found, internalMember{what: "member " + name + " of", fix: name, uses: []string{name}})
				}
			}
			if isTypeDeclaration(kind) {
				continue
			}
		}
		found = append(found, internalMembers(tree, c, names)...)
	}
	return found
}

func extensionMembers(tree *treesitter.Tree, class *treesitter.Node) []string {
	var names []string
	tree.Walk(class, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "block", "arrow_expression_clause":
			return false
		case "extension_body":
			for _, c := range n.Children() {
				names = append(names, memberNames(tree, c)...)
			}
			return false
		case "method_declaration":
			if name := declaredName(tree, n); name != nil && extendsParameter(tree, n) {
				names = append(names, identifier(tree, name))
			}
			return false
		}
		return true
	})
	return names
}

func extendsParameter(tree *treesitter.Tree, method *treesitter.Node) bool {
	parameters := tree.FirstChild(method, "parameter_list")
	if parameters == nil {
		return false
	}
	first := tree.FirstChild(parameters, "parameter")
	return first != nil && slices.ContainsFunc(first.Children(), func(c *treesitter.Node) bool { return tree.Text(c) == "this" })
}

func (f *sourceFacts) addMentions(tree *treesitter.Tree) {
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		kind := tree.Type(n)
		if kind == "identifier" {
			f.mentions[identifier(tree, n)] = true
		}
		for _, name := range impliedNames[kind] {
			f.mentions[name] = true
		}
		return true
	})
}

func (f *sourceFacts) addNames(tree *treesitter.Tree, n *treesitter.Node) {
	if n == nil {
		return
	}
	children := n.Children()
	switch kind := tree.Type(n); {
	case kind == "identifier":
		f.names[identifier(tree, n)] = true
	case kind == "member_access_expression" || kind == "qualified_name" || kind == "alias_qualified_name":
		f.names[plainName(tree, n)] = true
		for i, c := range children {
			if i == 0 {
				f.addNames(tree, c)
			} else if tree.Type(c) == "generic_name" {
				f.addNames(tree, tree.FirstChild(c, "type_argument_list"))
			}
		}
	default:
		var declared *treesitter.Node
		if strings.HasSuffix(kind, "_declaration") || kind == "parameter" || kind == "variable_declarator" {
			declared = declaredName(tree, n)
		}
		for _, c := range children {
			if declared == nil || c.StartByte() != declared.StartByte() {
				f.addNames(tree, c)
			}
		}
	}
}

func declaredName(tree *treesitter.Tree, n *treesitter.Node) *treesitter.Node {
	return tree.Field(n, "name")
}

func identifier(tree *treesitter.Tree, n *treesitter.Node) string {
	return strings.TrimPrefix(tree.Text(n), "@")
}

func (f sourceFacts) namesType(name, pkg string) bool {
	qualifiers := slices.Clone(f.aliases)
	for pkg != "" {
		qualifiers = append(qualifiers, pkg)
		_, pkg, _ = strings.Cut(pkg, ".")
	}
	for _, short := range []string{name, strings.TrimSuffix(name, "Attribute")} {
		if short != "" && (f.names[short] || slices.ContainsFunc(qualifiers, func(q string) bool { return f.names[q+"."+short] })) {
			return true
		}
	}
	return false
}

func (f sourceFacts) mentioned(names []string) (string, bool) {
	at := slices.IndexFunc(names, func(name string) bool { return f.mentions[name] })
	if at < 0 {
		return "", false
	}
	return names[at], true
}

func (f sourceFacts) usedOf(pkg string, from sourceFacts) (what, holder string) {
	for _, key := range slices.Sorted(maps.Keys(from.types)) {
		t := from.types[key]
		if _, own := f.types[key]; !own && f.namesType(t.name, pkg) {
			return "type " + t.name, t.name
		}
		if name, ok := f.mentioned(t.extensions); ok {
			return "extension method " + name, t.name
		}
	}
	return "", ""
}

func (f sourceFacts) internalOf(pkg string, from sourceFacts, public map[string]bool) (what, fix string) {
	for _, key := range slices.Sorted(maps.Keys(from.types)) {
		t := from.types[key]
		if public[key] {
			for _, member := range t.internals {
				if _, ok := f.mentioned(member.uses); ok {
					return "internal " + member.what, member.fix
				}
			}
			continue
		}
		if _, own := f.types[key]; !own && f.namesType(t.name, pkg) {
			return "internal type " + t.name + " of", t.name
		}
		if name, ok := f.mentioned(t.extensions); ok {
			return "extension method " + name + " of the internal type " + t.name + " of", t.name
		}
	}
	return "", ""
}

const byHand = "or list the files in a " + BinaryKind + " you write"

func checkSplit(main string, sources map[string]common.ParsedSource) error {
	own := sources[main].Facts.(sourceFacts)
	public := make(map[string]bool)
	for src, parsed := range sources {
		if src == main || parsed.Main {
			continue
		}
		for key, t := range parsed.Facts.(sourceFacts).types {
			public[key] = public[key] || t.public
		}
	}
	for _, src := range slices.Sorted(maps.Keys(sources)) {
		if src == main {
			continue
		}
		other := sources[src].Facts.(sourceFacts)
		if what, holder := other.usedOf(sources[main].Package, own); what != "" {
			return fmt.Errorf("%s defines main and gets its own %s, but %s uses its %s; move %s to a file without a main, %s", main, BinaryKind, src, what, holder, byHand)
		}
		if sources[src].Main {
			continue
		}
		for _, key := range slices.Sorted(maps.Keys(own.types)) {
			if own.types[key].partial && other.types[key].partial {
				name := own.types[key].name
				return fmt.Errorf("%s defines main and gets its own %s, but %s holds another part of its type %s; put %s in one file, %s", main, BinaryKind, src, name, name, byHand)
			}
		}
		if what, fix := own.internalOf(sources[src].Package, other, public); what != "" {
			return fmt.Errorf("%s defines main and gets its own %s, which cannot use the %s %s; make %s public, %s", main, BinaryKind, what, src, fix, byHand)
		}
		if other.globalUsing || own.globalUsing {
			holder := src
			if own.globalUsing {
				holder = main
			}
			return fmt.Errorf("%s defines main and gets its own %s, and the global using in %s cannot reach both the binary and the library; write plain usings in each file, %s", main, BinaryKind, holder, byHand)
		}
		if other.broken || own.broken {
			holder := src
			if own.broken {
				holder = main
			}
			return fmt.Errorf("%s defines main and gets its own %s, and Gazelle cannot parse all of %s to see whether that builds; fix its syntax, %s", main, BinaryKind, holder, byHand)
		}
	}
	return nil
}

func checkTestSplit(main string, source common.ParsedSource, test string, parsed common.ParsedSource) error {
	what, _ := parsed.Facts.(sourceFacts).usedOf(source.Package, source.Facts.(sourceFacts))
	if what == "" {
		return nil
	}
	return fmt.Errorf("%s defines main and gets its own %s, but the test %s uses its %s; move what the test needs to a file without a main", main, BinaryKind, test, what)
}
