package ownership

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"net/url"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
	"github.com/pelletier/go-toml/v2"
	"go.yaml.in/yaml/v3"
)

const schemaKey = "$schema"

type schemaPlan struct {
	srcs    []string
	schemas []string
	owns    common.EntryOwner
}

func (l *leftovers) planSchemas(f family, entries *common.Entries, srcs []string) schemaPlan {
	from := label.New(l.args.Config.RepoName, l.args.Rel, "")
	listed, named := map[string]bool{}, map[label.Label]bool{}
	known := true
	if existing := common.ExistingRule(l.args.File, f.kind, f.target); existing != nil {
		for _, name := range common.ListedFiles(l.args, existing, "srcs") {
			listed[name] = true
		}
		for _, entry := range existing.AttrStrings("schemas") {
			named[common.CanonicalLabel(from, entry)] = true
		}
		known = onlyFiles(entries, existing.Attr("srcs"))
	}
	plan := schemaPlan{}
	needed := map[string]bool{}
	take := func(name string) bool {
		found, err := l.schemasOf(path.Join(l.args.Rel, name))
		if err != nil {
			common.NoteSkipped(languageName, path.Join(l.args.Rel, name), err)
			known = false
		}
		var own []string
		for _, schema := range found {
			pkg := l.packageOf(schema)
			local := strings.TrimPrefix(strings.TrimPrefix(schema, pkg), "/")
			target := label.New("", pkg, local)
			switch {
			case pkg == l.args.Rel:
				own = append(own, local)
			case !named[target] && !listed[name]:
				common.NoticeForeignSchema(path.Join(l.args.Rel, name), target.String())
				return false
			}
		}
		for _, schema := range own {
			needed[schema] = true
		}
		return true
	}
	for _, name := range srcs {
		if take(name) {
			plan.srcs = append(plan.srcs, name)
		}
	}
	for name := range listed {
		if !slices.Contains(srcs, name) && !l.couldWrite(f, name) {
			take(name)
		}
	}
	for schema := range needed {
		plan.schemas = append(plan.schemas, schema)
	}
	slices.Sort(plan.schemas)
	plan.owns = func(entry string, kind common.EntryKind) bool {
		name, local := common.LocalSource(l.args.Rel, entry)
		return known && (kind == common.MissingEntry || kind == common.FileEntry && local && path.Ext(name) == ".json")
	}
	return plan
}

func onlyFiles(entries *common.Entries, srcs build.Expr) bool {
	list, literal := srcs.(*build.ListExpr)
	return srcs == nil || literal && common.AllMatch(entryKinds(entries, list), func(kind string) bool {
		return kind == string(common.FileEntry) || kind == string(common.MissingEntry)
	})
}

func entryKinds(entries *common.Entries, list *build.ListExpr) []string {
	var kinds []string
	for _, item := range list.List {
		kinds = append(kinds, string(entries.Classify(item)))
	}
	return kinds
}

func (l *leftovers) packageOf(file string) string {
	for dir := range common.Parents(file) {
		if dir == l.args.Rel || common.IsPackage(l.args.Config, dir) {
			return dir
		}
	}
	return ""
}

func (l *leftovers) schemasOf(file string) ([]string, error) {
	data, err := common.ReadOptional(filepath.Join(l.args.Config.RepoRoot, filepath.FromSlash(file)))
	if err != nil {
		return nil, err
	}
	seen := map[string]bool{}
	var found []string
	var follow func(from string, refs []string) error
	follow = func(from string, refs []string) error {
		for _, ref := range refs {
			schema, inside := schemaPath(from, ref)
			if !inside || seen[schema] || path.Ext(schema) != ".json" || !common.IsFile(l.args.Config, schema) {
				continue
			}
			seen[schema] = true
			found = append(found, schema)
			next, readErr := schemaRefs(l.args.Config, schema)
			if readErr != nil {
				return readErr
			}
			if followErr := follow(schema, next); followErr != nil {
				return followErr
			}
		}
		return nil
	}
	err = follow(file, declaredSchemas(file, data))
	return found, err
}

func schemaRefs(c *config.Config, schema string) ([]string, error) {
	data, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(schema)))
	if err != nil {
		return nil, err
	}
	var root any
	if json.Unmarshal(data, &root) != nil {
		return nil, nil
	}
	var refs []string
	collectRefs(root, func(ref string) {
		file, _, _ := strings.Cut(ref, "#")
		if decoded, decodeErr := url.PathUnescape(file); decodeErr == nil {
			refs = append(refs, decoded)
		}
	})
	return refs, nil
}

func collectRefs(value any, add func(ref string)) {
	switch value := value.(type) {
	case []any:
		for _, item := range value {
			collectRefs(item, add)
		}
	case map[string]any:
		for key, item := range value {
			if ref, text := item.(string); text && slices.Contains([]string{"$ref", "$dynamicRef", schemaKey}, key) {
				add(ref)
			}
			collectRefs(item, add)
		}
	}
}

func schemaPath(from, ref string) (string, bool) {
	if ref == "" || strings.HasPrefix(ref, "/") || strings.Contains(ref, "://") || strings.Contains(ref, "#") {
		return "", false
	}
	joined := path.Join(path.Dir(from), ref)
	return joined, joined != ".." && !strings.HasPrefix(joined, "../")
}

func declaredSchemas(name string, data []byte) []string {
	data = bytes.TrimPrefix(data, []byte("\ufeff"))
	if !bytes.Contains(data, []byte("schema")) {
		return nil
	}
	switch path.Ext(name) {
	case ".json5":
		return nil
	case ".toml":
		return tomlSchemas(data)
	case ".yaml", ".yml":
		return yamlSchemas(data)
	}
	root := map[string]any{}
	if common.UnmarshalJSONC(data, &root) != nil {
		return nil
	}
	return rootSchema(root)
}

func rootSchema(root map[string]any) []string {
	if schema, ok := root[schemaKey].(string); ok {
		return []string{schema}
	}
	return nil
}

func tomlSchemas(data []byte) []string {
	for line := range strings.Lines(string(data)) {
		words := strings.Fields(line)
		if len(words) > 0 && !strings.HasPrefix(words[0], "#") {
			break
		}
		if len(words) == 2 && words[0] == "#:schema" {
			return words[1:]
		}
	}
	root := map[string]any{}
	if toml.Unmarshal(data, &root) != nil {
		return nil
	}
	return rootSchema(root)
}

func yamlSchemas(data []byte) []string {
	var schemas []string
	decoder := yaml.NewDecoder(bytes.NewReader(data))
	for {
		var document yaml.Node
		err := decoder.Decode(&document)
		if errors.Is(err, io.EOF) {
			return schemas
		}
		if err != nil {
			return nil
		}
		declared := modelines(&document)
		if len(declared) == 0 {
			declared = rootKey(&document)
		}
		schemas = append(schemas, declared...)
	}
}

func rootKey(document *yaml.Node) []string {
	if len(document.Content) == 0 || document.Content[0].Kind != yaml.MappingNode {
		return nil
	}
	fields := document.Content[0].Content
	for i := 0; i+1 < len(fields); i += 2 {
		if fields[i].Value == schemaKey && fields[i+1].Kind == yaml.ScalarNode && fields[i+1].ShortTag() == "!!str" {
			return []string{fields[i+1].Value}
		}
	}
	return nil
}

func modelines(node *yaml.Node) []string {
	var schemas []string
	for _, comment := range []string{node.HeadComment, node.LineComment, node.FootComment} {
		for line := range strings.Lines(comment) {
			if schema, ok := modeline(line); ok {
				schemas = append(schemas, schema)
			}
		}
	}
	for _, child := range node.Content {
		schemas = append(schemas, modelines(child)...)
	}
	return schemas
}

func modeline(comment string) (string, bool) {
	settings, ok := strings.CutPrefix(strings.TrimSpace(strings.TrimLeft(strings.TrimSpace(comment), "#")), "yaml-language-server:")
	if !ok {
		return "", false
	}
	words := slices.DeleteFunc(strings.Fields(settings), func(word string) bool { return !strings.Contains(word, schemaKey) })
	if len(words) != 1 {
		return "", false
	}
	schema, ok := strings.CutPrefix(words[0], schemaKey+"=")
	return schema, ok && schema != ""
}
