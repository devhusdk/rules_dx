package ocaml

import (
	"maps"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/ocaml"
)

var grammar = sync.OnceValue(func() *ts.Language { return ocaml.Language() })

const interfacePrefix = "module type Dx_interface = sig\n"

func interfaceSource(content []byte) []byte {
	return slices.Concat([]byte(interfacePrefix), content, []byte("\nend\n"))
}

type Prelude struct {
	Modules []string
	Targets bool
}

func ParseImplementation(content []byte, prelude Prelude) []common.ImportRef {
	return references(content, prelude)
}

func ParseInterface(content []byte, prelude Prelude) []common.ImportRef {
	return references(interfaceSource(content), prelude)
}

func InterfaceModules(content []byte) []string {
	tree := treesitter.Parse(grammar(), interfaceSource(content))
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

type scope struct {
	parent *scope
	bound  map[string]*scope
	opaque bool
}

func (s *scope) child() *scope { return &scope{parent: s, bound: make(map[string]*scope)} }

func (s *scope) lookup(name string) (contents *scope, bound bool) {
	if s == nil {
		return nil, false
	}
	if contents, bound = s.bound[name]; bound {
		return contents, true
	}
	return s.parent.lookup(name)
}

func (s *scope) open(module string) {
	contents, bound := s.lookup(module)
	switch {
	case bound && contents != nil:
		maps.Copy(s.bound, contents.bound)
		s.opaque = s.opaque || contents.opaque
	case bound || !IsStdLib(module):
		s.opaque = true
	default:
		for _, inner := range stdlibModules[module] {
			s.bound[inner] = nil
		}
	}
}

func (s *scope) opened() bool { return s != nil && (s.opaque || s.parent.opened()) }

type refScanner struct {
	tree     *treesitter.Tree
	optional map[string]bool
}

func references(content []byte, prelude Prelude) []common.ImportRef {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	s := &refScanner{tree: tree, optional: make(map[string]bool)}
	file := (*scope)(nil).child()
	file.opaque = tree.HasError
	for _, module := range prelude.Modules {
		head, _, _ := strings.Cut(module, ".")
		s.refer(head, file)
		file.open(head)
	}
	file.opaque = file.opaque || prelude.Targets
	s.walk(tree.Root, file)
	refs := make([]common.ImportRef, 0, len(s.optional))
	for _, name := range slices.Sorted(maps.Keys(s.optional)) {
		refs = append(refs, common.ImportRef{Spec: name, Root: name, Optional: s.optional[name]})
	}
	return refs
}

func (s *refScanner) refer(name string, in *scope) {
	if _, bound := in.lookup(name); bound {
		return
	}
	optional, seen := s.optional[name]
	s.optional[name] = in.opened() && (optional || !seen)
}

func (s *refScanner) walkAll(nodes []*treesitter.Node, in *scope) {
	for _, n := range nodes {
		s.walk(n, in)
	}
}

func named(n *treesitter.Node) []*treesitter.Node {
	var out []*treesitter.Node
	for _, c := range n.Children() {
		if c.IsNamed() {
			out = append(out, c)
		}
	}
	return out
}

func (s *refScanner) walk(n *treesitter.Node, in *scope) {
	kind := s.tree.Type(n)
	children := named(n)
	switch kind {
	case "comment", "attribute", "item_attribute", "floating_attribute":
	case "module_path", "extended_module_path":
		if len(children) > 0 && s.tree.Type(children[0]) == "module_name" {
			s.refer(s.tree.Text(children[0]), in)
			return
		}
		s.walkAll(children, in)
	case "module_definition":
		if s.tree.FirstChild(n, "rec") != nil {
			for _, c := range children {
				s.bindName(c, in)
			}
		}
		s.walkAll(children, in)
	case "module_binding":
		s.walkAll(children, in.child())
		s.bindName(n, in)
	case "module_parameter", "package_pattern":
		s.walkAll(children, in)
		s.bindName(n, in)
	case "constrain_module", "constrain_module_type", "constrain_type":
		if len(children) > 0 {
			s.walkAll(children[1:], in)
		}
	case "let_binding":
		if len(children) > 0 {
			s.walkAll(children[1:], in.child())
			s.walk(children[0], in)
		}
	case "open_module", "open_module_signature", "include_module", "include_module_type":
		for _, c := range children {
			if s.tree.Type(c) == "structure" {
				s.walkAll(named(c), in)
				continue
			}
			s.walk(c, in)
			s.open(c, in)
		}
	case "local_open_expression", "local_open_pattern", "local_open_type":
		inner := in.child()
		if len(children) > 0 {
			s.walk(children[0], in)
			s.open(children[0], inner)
			s.walkAll(children[1:], inner)
		}
	case "extension", "item_extension":
		inner := in.child()
		inner.opaque = true
		s.walkAll(children, inner)
	case "value_definition", "parameter", "ERROR":
		s.walkAll(children, in)
	default:
		if !strings.HasSuffix(kind, "_pattern") {
			in = in.child()
		}
		s.walkAll(children, in)
	}
}

func (s *refScanner) bindName(n *treesitter.Node, in *scope) {
	if name := s.tree.FirstChild(n, "module_name"); name != nil {
		in.bound[s.tree.Text(name)] = s.contents(n)
	}
}

func (s *refScanner) contents(binding *treesitter.Node) *scope {
	children := named(binding)
	if len(children) != 2 || s.tree.Type(children[1]) != "structure" {
		return nil
	}
	inside := (*scope)(nil).child()
	for _, item := range named(children[1]) {
		switch s.tree.Type(item) {
		case "module_definition":
			for _, c := range named(item) {
				s.bindName(c, inside)
			}
		case "include_module", "item_extension", "ERROR":
			inside.opaque = true
		}
	}
	return inside
}

var moduleExpressions = []string{"extended_module_path", "module_application", "module_path", "module_type_of", "module_type_path"}

func (s *refScanner) open(n *treesitter.Node, in *scope) {
	switch s.tree.Type(n) {
	case "attribute_id", "attribute", "item_attribute", "comment":
		return
	}
	head, whole := n, true
	for slices.Contains(moduleExpressions, s.tree.Type(head)) {
		children := named(head)
		if len(children) == 0 {
			break
		}
		head, whole = children[0], whole && len(children) == 1
	}
	if _, bound := in.lookup(s.tree.Text(head)); s.tree.Type(head) != "module_name" || bound && !whole {
		in.opaque = true
		return
	}
	in.open(s.tree.Text(head))
}
