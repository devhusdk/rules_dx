package php

import (
	"bytes"
	"maps"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/php"
)

var grammar = sync.OnceValue(func() *ts.Language { return php.Language() })

var reserved = map[string]bool{
	"self": true, "static": true, "parent": true,
	"array": true, "callable": true, "bool": true, "boolean": true, "int": true, "integer": true,
	"float": true, "double": true, "string": true, "iterable": true, "object": true, "mixed": true,
	"never": true, "void": true, "null": true, "false": true, "true": true,
}

type parsedFile struct {
	declares, imports, quoted []string
	testCase, phpunit, pest   bool
}

func (f parsedFile) holdsTests() bool { return f.testCase || f.pest }

var quotedClass = regexp.MustCompile(`^\\?([\p{L}_][\p{L}\p{N}_]*(?:\\[\p{L}_][\p{L}\p{N}_]*)+)(?:::[\p{L}_][\p{L}\p{N}_]*)?$`)

func Parse(content []byte) (declares, imports []string) {
	file := parseFile(content)
	return file.declares, file.imports
}

func parseFile(content []byte) parsedFile {
	content = bytes.TrimPrefix(content, []byte("\xef\xbb\xbf"))
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	p := &parser{tree: tree, decl: map[string]struct{}{}, imps: map[string]struct{}{}, quoted: map[string]struct{}{}}
	p.resetScope("")
	if tree.Root != nil {
		for _, c := range tree.Root.Children() {
			p.statement(c)
		}
	}
	return parsedFile{declares: slices.Sorted(maps.Keys(p.decl)), imports: slices.Sorted(maps.Keys(p.imps)), quoted: slices.Sorted(maps.Keys(p.quoted)), testCase: declaresTestCase(tree), phpunit: declaresPHPUnitCase(tree), pest: declaresPestTest(tree)}
}

func declaresTestCase(tree *treesitter.Tree) bool {
	return declaresSubclass(tree, func(*treesitter.Node) bool { return true })
}

func declaresPHPUnitCase(tree *treesitter.Tree) bool {
	return declaresSubclass(tree, func(base *treesitter.Node) bool {
		return strings.HasSuffix(strings.TrimSpace(tree.Text(base)), "TestCase")
	})
}

func declaresSubclass(tree *treesitter.Tree, extends func(base *treesitter.Node) bool) bool {
	if tree.Root == nil {
		return false
	}
	var concreteSubclass func(n *treesitter.Node) bool
	concreteSubclass = func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "namespace_definition", "compound_statement":
			return slices.ContainsFunc(n.Children(), concreteSubclass)
		case "class_declaration":
			base := func(c *treesitter.Node) bool { return tree.Type(c) == "base_clause" && extends(c) }
			abstract := func(c *treesitter.Node) bool { return tree.Type(c) == "abstract_modifier" }
			return slices.ContainsFunc(n.Children(), base) && !slices.ContainsFunc(n.Children(), abstract)
		}
		return false
	}
	return slices.ContainsFunc(tree.Root.Children(), concreteSubclass)
}

type parser struct {
	tree    *treesitter.Tree
	ns      string
	aliases map[string]string
	decl    map[string]struct{}
	imps    map[string]struct{}
	quoted  map[string]struct{}
}

func (p *parser) resetScope(ns string) {
	p.ns = ns
	p.aliases = map[string]string{}
}

func (p *parser) qualify(name string) string {
	if p.ns == "" {
		return name
	}
	return p.ns + `\` + name
}

func (p *parser) statement(n *treesitter.Node) {
	switch p.tree.Type(n) {
	case "namespace_definition":
		var ns string
		var body *treesitter.Node
		for _, c := range n.Children() {
			switch p.tree.Type(c) {
			case "namespace_name":
				ns = p.tree.Dotted(c)
			case "compound_statement":
				body = c
			}
		}
		if body == nil {
			p.resetScope(ns)
			return
		}
		outer, outerAliases := p.ns, p.aliases
		p.resetScope(ns)
		for _, c := range body.Children() {
			p.statement(c)
		}
		p.ns, p.aliases = outer, outerAliases
	case "class_declaration", "interface_declaration", "trait_declaration", "enum_declaration":
		p.declareNamed(n)
		p.visit(n)
	case "function_definition":
		p.declareNamed(n)
		p.visit(n)
	case "const_declaration":
		for _, c := range n.Children() {
			if p.tree.Type(c) == "const_element" {
				for _, e := range c.Children() {
					if p.tree.Type(e) == "name" {
						p.decl[p.qualify(p.tree.Text(e))] = struct{}{}
						break
					}
				}
			}
		}
		p.visit(n)
	default:
		p.visit(n)
	}
}

func (p *parser) declareNamed(n *treesitter.Node) {
	for _, c := range n.Children() {
		if p.tree.Type(c) == "name" {
			p.decl[p.qualify(p.tree.Text(c))] = struct{}{}
			return
		}
	}
}

func (p *parser) visit(n *treesitter.Node) {
	p.tree.Walk(n, func(c *treesitter.Node) bool {
		switch p.tree.Type(c) {
		case "namespace_use_declaration":
			p.useDeclaration(c)
			return false
		case "qualified_name", "relative_name":
			p.ref(p.tree.Dotted(c))
			return false
		case "string", "encapsed_string":
			text := strings.Trim(p.tree.Text(c), `'"`)
			if match := quotedClass.FindStringSubmatch(strings.ReplaceAll(text, `\\`, `\`)); match != nil {
				p.quoted[match[1]] = struct{}{}
			}
		case "base_clause", "class_interface_clause", "use_declaration", "named_type", "object_creation_expression", "attribute":
			p.nameChildren(c, -1)
		case "scoped_call_expression", "scoped_property_access_expression", "class_constant_access_expression":
			p.nameChildren(c, 1)
		case "binary_expression":
			kids := c.Children()
			for i := 0; i+1 < len(kids); i++ {
				if p.tree.Type(kids[i]) == "instanceof" && p.tree.Type(kids[i+1]) == "name" {
					p.ref(p.tree.Text(kids[i+1]))
				}
			}
		}
		return true
	})
}

func (p *parser) nameChildren(n *treesitter.Node, limit int) {
	for i, c := range n.Children() {
		if limit > 0 && i >= limit {
			return
		}
		if p.tree.Type(c) == "name" {
			p.ref(p.tree.Text(c))
		}
		if limit > 0 {
			return
		}
	}
}

func (p *parser) ref(raw string) {
	name := strings.TrimSpace(raw)
	switch {
	case name == "":
		return
	case strings.HasPrefix(name, `\`):
		name = name[1:]
	case strings.HasPrefix(name, `namespace\`):
		name = p.qualify(name[len(`namespace\`):])
	default:
		first, rest, _ := strings.Cut(name, `\`)
		if rest == "" && reserved[strings.ToLower(first)] {
			return
		}
		if target, ok := p.aliases[strings.ToLower(first)]; ok {
			name = target
			if rest != "" {
				name += `\` + rest
			}
		} else {
			name = p.qualify(name)
		}
	}
	if name != "" {
		p.imps[name] = struct{}{}
	}
}

func (p *parser) useDeclaration(n *treesitter.Node) {
	kind := ""
	prefix := ""
	for _, c := range n.Children() {
		switch t := p.tree.Type(c); t {
		case "function", "const":
			kind = t
		case "namespace_name":
			prefix = strings.TrimPrefix(p.tree.Dotted(c), `\`) + `\`
		case "namespace_use_clause":
			p.useClause(c, kind, "")
		case "namespace_use_group":
			for _, g := range c.Children() {
				if p.tree.Type(g) == "namespace_use_clause" {
					p.useClause(g, kind, prefix)
				}
			}
		}
	}
}

func (p *parser) useClause(n *treesitter.Node, kind, prefix string) {
	var full, alias string
	seenAs := false
	for _, c := range n.Children() {
		switch t := p.tree.Type(c); t {
		case "function", "const":
			kind = t
		case "as":
			seenAs = true
		case "name":
			if seenAs {
				alias = p.tree.Text(c)
			} else {
				full = p.tree.Text(c)
			}
		case "qualified_name", "namespace_name":
			full = p.tree.Dotted(c)
		}
	}
	full = prefix + strings.TrimPrefix(full, `\`)
	if full == "" || full == prefix {
		return
	}
	p.imps[full] = struct{}{}
	if kind != "" {
		return
	}
	if alias == "" {
		alias = full[strings.LastIndex(full, `\`)+1:]
	}
	p.aliases[strings.ToLower(alias)] = full
}
