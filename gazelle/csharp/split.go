package csharp

import (
	"fmt"
	"maps"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

type declaredType struct {
	public  bool
	partial bool
}

type sourceFacts struct {
	types       map[string]declaredType
	names       map[string]bool
	globalUsing bool
}

func treeFacts(tree *treesitter.Tree) sourceFacts {
	facts := sourceFacts{types: make(map[string]declaredType), names: make(map[string]bool)}
	facts.addTypes(tree)
	facts.addNames(tree, tree.Root)
	return facts
}

func (f *sourceFacts) addTypes(tree *treesitter.Tree) {
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "global_statement":
			if _, declared := f.types["Program"]; !declared {
				f.types["Program"] = declaredType{partial: true}
			}
			return false
		case "class_declaration", "struct_declaration", "interface_declaration", "enum_declaration",
			"record_declaration", "record_struct_declaration", "delegate_declaration":
			if name := declaredName(tree, n); name != nil && !hasModifier(tree, n, "file") {
				f.types[identifier(tree, name)] = declaredType{public: hasModifier(tree, n, "public"), partial: hasModifier(tree, n, "partial")}
			}
			return false
		case "using_directive":
			f.globalUsing = f.globalUsing || tree.FirstChild(n, "global") != nil
			return false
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

func (f sourceFacts) uses(pkg string, from sourceFacts, kept func(declaredType) bool) string {
	for _, name := range slices.Sorted(maps.Keys(from.types)) {
		if _, own := f.types[name]; !own && kept(from.types[name]) && (f.names[name] || pkg != "" && f.names[pkg+"."+name]) {
			return name
		}
	}
	return ""
}

const byHand = "or list the files in a " + BinaryKind + " you write"

func checkSplit(main string, sources map[string]common.ParsedSource) error {
	own := sources[main].Facts.(sourceFacts)
	for _, src := range slices.Sorted(maps.Keys(sources)) {
		if src == main {
			continue
		}
		other := sources[src].Facts.(sourceFacts)
		if name := other.uses(sources[main].Package, own, func(declaredType) bool { return true }); name != "" {
			return fmt.Errorf("%s defines main and gets its own %s, but %s uses its type %s; move %s to a file without a main, %s", main, BinaryKind, src, name, name, byHand)
		}
		if sources[src].Main {
			continue
		}
		for _, name := range slices.Sorted(maps.Keys(own.types)) {
			if own.types[name].partial && other.types[name].partial {
				return fmt.Errorf("%s defines main and gets its own %s, but %s holds another part of its type %s; put %s in one file, %s", main, BinaryKind, src, name, name, byHand)
			}
		}
		if name := own.uses(sources[src].Package, other, func(t declaredType) bool { return !t.public }); name != "" {
			return fmt.Errorf("%s defines main and gets its own %s, which cannot use the internal type %s of %s; make %s public, %s", main, BinaryKind, name, src, name, byHand)
		}
		if other.globalUsing || own.globalUsing {
			holder := src
			if own.globalUsing {
				holder = main
			}
			return fmt.Errorf("%s defines main and gets its own %s, and the global using in %s cannot reach both the binary and the library; write plain usings in each file, %s", main, BinaryKind, holder, byHand)
		}
	}
	return nil
}
