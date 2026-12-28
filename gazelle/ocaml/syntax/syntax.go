package syntax

import (
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/ocaml"
)

var Grammar = sync.OnceValue(func() *ts.Language { return ocaml.Language() })

const interfacePrefix = "module type Dx_interface = sig\n"

func InterfaceSource(content []byte) []byte {
	return slices.Concat([]byte(interfacePrefix), content, []byte("\nend\n"))
}

func InterfaceModules(content []byte) []string {
	tree := treesitter.Parse(Grammar(), InterfaceSource(content))
	defer tree.Release()
	var names []string
	signature := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "signature":
			first := !signature
			signature = true
			return first
		case "module_binding":
			names = append(names, tree.Text(tree.FirstChild(n, "module_name")))
			return false
		}
		return true
	})
	slices.Sort(names)
	return slices.Compact(names)
}

func ModuleName(stem string) string {
	if stem == "" {
		return ""
	}
	return strings.ToUpper(stem[:1]) + stem[1:]
}
