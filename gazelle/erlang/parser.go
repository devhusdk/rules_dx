package erlang

import (
	"maps"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/erlang"
)

var grammar = sync.OnceValue(func() *ts.Language { return erlang.Language() })

type Refs struct {
	Modules     []string
	Transforms  []string
	Includes    []string
	IncludeLibs []string
	NifNames    []string
}

func ParseRefs(content []byte) Refs {
	e := &evaluation{macros: macros{rest: unknown}}
	e.include = func(string, truth) { e.forget() }
	e.run(parseUnit(content), on)
	return mergeRefs(e.found...)
}

func mergeRefs(all ...Refs) Refs {
	var out Refs
	for _, refs := range all {
		out.Modules = append(out.Modules, refs.Modules...)
		out.Transforms = append(out.Transforms, refs.Transforms...)
		out.Includes = append(out.Includes, refs.Includes...)
		out.IncludeLibs = append(out.IncludeLibs, refs.IncludeLibs...)
		out.NifNames = append(out.NifNames, refs.NifNames...)
	}
	for _, list := range []*[]string{&out.Modules, &out.Transforms, &out.Includes, &out.IncludeLibs, &out.NifNames} {
		slices.Sort(*list)
		*list = slices.Compact(*list)
	}
	return out
}

func collectRefs(tree *treesitter.Tree, form *treesitter.Node) Refs {
	modules, transforms, includes, includeLibs, nifs := set{}, set{}, set{}, set{}, set{}
	tree.Walk(form, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "behaviour_attribute", "import_attribute":
			if a := firstAtom(tree, n); a != "" {
				modules.add(a)
			}
		case "compile_options_attribute":
			tree.Walk(n, func(c *treesitter.Node) bool {
				if tree.Type(c) != "tuple" {
					return true
				}
				var atoms []string
				for _, k := range c.Children() {
					if tree.Type(k) == "atom" {
						atoms = append(atoms, atomText(tree.Text(k)))
					}
				}
				if len(atoms) == 2 && atoms[0] == "parse_transform" {
					modules.add(atoms[1])
					transforms.add(atoms[1])
				}
				return true
			})
		case "pp_include":
			addStrings(tree, n, includes)
		case "pp_include_lib":
			addStrings(tree, n, includeLibs)
		case "remote":
			remote(tree, n, modules, nifs)
		case "external_fun":
			for _, c := range n.Children() {
				if tree.Type(c) == "module" {
					modules.add(firstAtom(tree, c))
				}
			}
		}
		return true
	})
	return Refs{Modules: modules.sorted(), Transforms: transforms.sorted(), Includes: includes.sorted(), IncludeLibs: includeLibs.sorted(), NifNames: nifs.sorted()}
}

func addStrings(tree *treesitter.Tree, n *treesitter.Node, found set) {
	for _, c := range n.Children() {
		if tree.Type(c) == "string" {
			found[strings.Trim(tree.Text(c), `"`)] = struct{}{}
		}
	}
}

func remote(tree *treesitter.Tree, n *treesitter.Node, modules, nifs set) {
	module, fun := "", ""
	var args *treesitter.Node
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "remote_module":
			module = firstAtom(tree, c)
		case "call":
			for _, k := range c.Children() {
				switch tree.Type(k) {
				case "atom":
					fun = atomText(tree.Text(k))
				case "expr_args":
					args = k
				}
			}
		}
	}
	if module == "" {
		return
	}
	modules.add(module)
	if module == "erlang" && fun == "load_nif" && args != nil {
		last := ""
		for _, c := range args.Children() {
			if tree.Type(c) == "," {
				break
			}
			tree.Walk(c, func(k *treesitter.Node) bool {
				if tree.Type(k) == "string" {
					last = strings.Trim(tree.Text(k), `"`)
				}
				return true
			})
		}
		if i := strings.LastIndexByte(last, '/'); i >= 0 {
			last = last[i+1:]
		}
		nifs.add(last)
	}
}

func firstAtom(tree *treesitter.Tree, n *treesitter.Node) string {
	for _, c := range n.Children() {
		if tree.Type(c) == "atom" {
			return atomText(tree.Text(c))
		}
	}
	return ""
}

func atomText(s string) string { return strings.Trim(s, "'") }

type set map[string]struct{}

func (s set) add(v string) {
	if atomPattern.MatchString(v) {
		s[v] = struct{}{}
	}
}

func (s set) sorted() []string {
	return slices.Sorted(maps.Keys(s))
}
