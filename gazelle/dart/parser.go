package dart

import (
	"fmt"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/dart"
)

var grammar = sync.OnceValue(func() *ts.Language { return dart.Language() })

type Directive struct {
	Kind string
	URI  string
}

var directiveKeywords = map[string]bool{"import": true, "export": true, "part": true, "library": true}

func ParseDirectives(content []byte) ([]Directive, error) {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return nil, fmt.Errorf("cannot parse Dart source")
	}
	var out []Directive
	for _, c := range tree.Root.Children() {
		typ := tree.Type(c)
		if strings.Contains(typ, "comment") || strings.Contains(typ, "script") || typ == "annotation" {
			continue
		}
		if typ == "ERROR" || c.HasError() {
			return nil, fmt.Errorf("syntax error in the directives at byte %d", c.StartByte())
		}
		text := directiveText(tree, c)
		kind := firstWord(text)
		if !directiveKeywords[kind] {
			return out, nil
		}
		isPartOf := false
		if kind == "part" {
			isPartOf = strings.HasPrefix(strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(text), "part")), "of")
		}
		if kind == "library" || isPartOf {
			continue
		}
		uris, err := directiveURIs(tree, c)
		if err != nil {
			return nil, err
		}
		if len(uris) == 0 {
			return nil, fmt.Errorf("%s directive at byte %d has no URI", kind, c.StartByte())
		}
		for _, u := range uris {
			out = append(out, Directive{Kind: kind, URI: u})
		}
	}
	return out, nil
}

func directiveText(tree *treesitter.Tree, n *treesitter.Node) string {
	text := tree.Text(n)
	for _, c := range n.Children() {
		typ := tree.Type(c)
		if typ == "annotation" || strings.Contains(typ, "comment") {
			continue
		}
		if strings.HasPrefix(tree.Text(c), "@") {
			return directiveText(tree, c)
		}
		return text[c.StartByte()-n.StartByte():]
	}
	return text
}

func firstWord(s string) string {
	s = strings.TrimSpace(s)
	end := 0
	for end < len(s) && (s[end] >= 'a' && s[end] <= 'z') {
		end++
	}
	return s[:end]
}

func directiveURIs(tree *treesitter.Tree, n *treesitter.Node) ([]string, error) {
	var out []string
	var err error
	var walk func(n *treesitter.Node, afterEq bool)
	walk = func(n *treesitter.Node, afterEq bool) {
		prevEq := false
		for _, c := range n.Children() {
			typ := tree.Type(c)
			switch {
			case strings.Contains(typ, "comment"), typ == "annotation":
			case typ == "string_literal":
				if !prevEq {
					u, e := decodeString(tree.Text(c))
					if e != nil && err == nil {
						err = e
					}
					out = append(out, u)
				}
			default:
				walk(c, false)
			}
			if c.ChildCount() == 0 {
				prevEq = tree.Text(c) == "=="
			} else {
				prevEq = false
			}
		}
	}
	walk(n, false)
	return out, err
}

func decodeString(lit string) (string, error) {
	s := lit
	raw := false
	if strings.HasPrefix(s, "r") {
		raw = true
		s = s[1:]
	}
	for _, q := range []string{`'''`, `"""`, `'`, `"`} {
		if strings.HasPrefix(s, q) && strings.HasSuffix(s, q) && len(s) >= 2*len(q) {
			s = s[len(q) : len(s)-len(q)]
			if !raw && strings.ContainsAny(s, "$\\") {
				return "", fmt.Errorf("URI %s uses an interpolation or escape; write a plain string", lit)
			}
			if s == "" {
				return "", fmt.Errorf("empty URI")
			}
			return s, nil
		}
	}
	return "", fmt.Errorf("cannot read URI %s", lit)
}
