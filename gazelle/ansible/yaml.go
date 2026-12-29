package ansible

import (
	"bytes"
	"errors"
	"io"
	"regexp"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common/broken"

	"go.yaml.in/yaml/v3"
)

const plainParam = ""

var (
	jinjaBlock = regexp.MustCompile(`(?s)\{\{.*?\}\}|\{%.*?%\}`)
	dottedName = regexp.MustCompile(`[A-Za-z_]\w*(?:\.[A-Za-z_]\w*){2,}`)
)

type entry struct {
	key   string
	value *yaml.Node
}

func parseDocuments(content []byte) ([]*yaml.Node, error) {
	var docs []*yaml.Node
	decoder := yaml.NewDecoder(bytes.NewReader(content))
	for {
		var doc yaml.Node
		err := decoder.Decode(&doc)
		if errors.Is(err, io.EOF) {
			return docs, nil
		}
		if err != nil {
			broken.Note(content)
			return nil, err
		}
		docs = append(docs, doc.Content...)
	}
}

func target(n *yaml.Node) *yaml.Node {
	if n != nil && n.Kind == yaml.AliasNode {
		return n.Alias
	}
	return n
}

func entriesOf(n *yaml.Node) []entry {
	seen := map[string]bool{}
	visited := map[*yaml.Node]bool{}
	var out []entry
	var add func(n *yaml.Node)
	add = func(n *yaml.Node) {
		n = target(n)
		if n == nil || visited[n] {
			return
		}
		visited[n] = true
		if n.Kind == yaml.SequenceNode {
			for _, item := range n.Content {
				add(item)
			}
			return
		}
		if n.Kind != yaml.MappingNode {
			return
		}
		var merged []*yaml.Node
		for i := 0; i+1 < len(n.Content); i += 2 {
			key, value := target(n.Content[i]), n.Content[i+1]
			switch {
			case key.ShortTag() == "!!merge":
				merged = append(merged, value)
			case key.Kind == yaml.ScalarNode && !seen[key.Value]:
				seen[key.Value] = true
				out = append(out, entry{key.Value, value})
			}
		}
		for _, value := range merged {
			add(value)
		}
	}
	if n = target(n); n != nil && n.Kind == yaml.MappingNode {
		add(n)
	}
	return out
}

func itemsOf(n *yaml.Node) []*yaml.Node {
	if n = target(n); n != nil && n.Kind == yaml.SequenceNode {
		return n.Content
	}
	return nil
}

func textOf(n *yaml.Node) string {
	if n = target(n); n != nil && n.Kind == yaml.ScalarNode {
		return n.Value
	}
	return ""
}

func textsOf(n *yaml.Node) []string {
	if text := textOf(n); text != "" {
		return []string{text}
	}
	var out []string
	for _, item := range itemsOf(n) {
		if text := textOf(item); text != "" {
			out = append(out, text)
		}
	}
	return out
}

func valueOf(n *yaml.Node, key string) *yaml.Node {
	for _, e := range entriesOf(n) {
		if e.key == key {
			return e.value
		}
	}
	return nil
}

func paramsOf(n *yaml.Node) map[string]string {
	params := map[string]string{}
	for _, e := range entriesOf(n) {
		params[e.key] = textOf(e.value)
	}
	text := textOf(n)
	if !strings.Contains(text, "=") {
		if text != "" {
			params[plainParam] = text
		}
		return params
	}
	var plain []string
	for field := range strings.FieldsSeq(text) {
		if key, value, ok := strings.Cut(field, "="); ok {
			params[key] = strings.Trim(value, `"'`)
		} else {
			plain = append(plain, field)
		}
	}
	params[plainParam] = strings.Join(plain, " ")
	return params
}

func expressionNames(text string, bare bool) []string {
	blocks := []string{text}
	if !bare {
		blocks = jinjaBlock.FindAllString(text, -1)
	}
	var out []string
	for _, block := range blocks {
		for _, name := range dottedName.FindAllString(block, -1) {
			if collection := collectionOf(name); collection != "" {
				out = append(out, collection)
			}
		}
	}
	return out
}
