package avro

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var primitives = []string{"null", "boolean", "int", "long", "float", "double", "bytes", "string"}

var idlToken = regexp.MustCompile(`@namespace\s*\(\s*"([^"\n]*)"\s*\)|` + common.QuotedString +
	"|\\bnamespace\\s+([\\w.`]+)\\s*;|\\b(protocol|record|error|enum|fixed)\\s+([\\w.`]+)\\s*[{(]")

type schemaTypes struct {
	defined map[string]bool
	used    map[string]bool
}

func (t schemaTypes) imported() []string {
	return slices.DeleteFunc(slices.Sorted(maps.Keys(t.used)), func(name string) bool { return t.defined[name] })
}

func parseSchema(content []byte) (schemaTypes, error) {
	types := schemaTypes{defined: make(map[string]bool), used: make(map[string]bool)}
	stripped := common.StripIDLComments(content, false)
	var schema any
	if err := json.Unmarshal(stripped, &schema); err != nil {
		if syntax, ok := errors.AsType[*json.SyntaxError](err); ok {
			before := stripped[:max(syntax.Offset-1, 0)]
			line := bytes.Count(before, []byte("\n")) + 1
			return types, fmt.Errorf("line %d column %d: %w", line, len(before)-bytes.LastIndexByte(before, '\n'), err)
		}
		return types, err
	}
	types.read(schema, "")
	return types, nil
}

func (t schemaTypes) read(schema any, namespace string) {
	switch schema := schema.(type) {
	case string:
		if !slices.Contains(primitives, schema) {
			t.used[fullName(schema, namespace)] = true
		}
	case []any:
		for _, branch := range schema {
			t.read(branch, namespace)
		}
	case map[string]any:
		t.readObject(schema, namespace)
	}
}

func (t schemaTypes) readObject(schema map[string]any, namespace string) {
	switch schema["type"] {
	case "array":
		t.read(schema["items"], namespace)
	case "map":
		t.read(schema["values"], namespace)
	case "record", "error", "enum", "fixed":
		if own, ok := schema["namespace"].(string); ok {
			namespace = own
		}
		name, ok := schema["name"].(string)
		if !ok {
			return
		}
		name = fullName(name, namespace)
		t.defined[name] = true
		namespace = name[:max(strings.LastIndexByte(name, '.'), 0)]
		t.readFields(schema["fields"], namespace)
	default:
		t.read(schema["type"], namespace)
	}
}

func (t schemaTypes) readFields(fields any, namespace string) {
	list, ok := fields.([]any)
	if !ok {
		return
	}
	for _, item := range list {
		if field, isField := item.(map[string]any); isField {
			t.read(field["type"], namespace)
		}
	}
}

func fullName(name, namespace string) string {
	if namespace == "" || strings.Contains(name, ".") {
		return name
	}
	return namespace + "." + name
}

func idlTypes(content []byte) []string {
	var names []string
	var namespace, annotated string
	for _, m := range idlToken.FindAllStringSubmatch(string(common.StripIDLComments(content, false)), -1) {
		name := strings.ReplaceAll(m[4], "`", "")
		switch {
		case m[1] != "":
			annotated = m[1]
		case m[2] != "":
			namespace = strings.ReplaceAll(m[2], "`", "")
		case m[3] == "protocol":
			namespace, annotated = annotated, ""
		case m[3] != "":
			own := namespace
			if annotated != "" {
				own, annotated = annotated, ""
			}
			names = append(names, fullName(name, own))
		}
	}
	return names
}

func definedTypes(content []byte) []string {
	if types, err := parseSchema(content); err == nil {
		return slices.Sorted(maps.Keys(types.defined))
	}
	return idlTypes(content)
}

func typeNames(path string) ([]string, error) {
	content, err := common.ReadOptional(path)
	if err == nil && filepath.Ext(path) == ".avsc" && content != nil {
		_, err = parseSchema(content)
	}
	return definedTypes(content), err
}
