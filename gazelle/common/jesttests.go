package common

import (
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

const jestTestsDir = "__tests__"

var jestTestCalls = []string{"describe", "fdescribe", "fit", "it", "test", "xdescribe", "xit", "xtest"}

func callsJestTests(src []byte) bool {
	tree, lang := parseJS(src)
	defer tree.Release()
	if tree.Root == nil {
		return false
	}
	found := false
	var visit func(root *treesitter.Node)
	visit = func(root *treesitter.Node) {
		treesitter.Walk(root, func(n *treesitter.Node) bool {
			switch kind := n.Type(lang); {
			case found || slices.Contains(jsFunctions, kind):
				return false
			case kind == "arguments":
				for _, arg := range n.Children() {
					body := arg.ChildByFieldName("body", lang)
					if slices.Contains(jsFunctions, arg.Type(lang)) && body != nil {
						visit(body)
					}
				}
			case kind == "call_expression":
				callee := n
				for callee != nil && callee.Type(lang) != "identifier" {
					switch callee.Type(lang) {
					case "call_expression":
						callee = callee.ChildByFieldName("function", lang)
					case "member_expression":
						callee = callee.ChildByFieldName("object", lang)
					default:
						callee = nil
					}
				}
				found = callee != nil && slices.Contains(jestTestCalls, treesitter.Text(callee, src))
			}
			return !found
		})
	}
	visit(tree.Root)
	return found
}
