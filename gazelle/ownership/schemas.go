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

var schemaTargets = func() map[string]string {
	targets := make(map[string]string)
	for _, f := range leftoverFamilies {
		if f.schemas {
			targets[f.kind] = f.target
		}
	}
	return targets
}()

func canNameSchema(base string) bool {
	return !common.IsLockFile(base) && slices.ContainsFunc(leftoverFamilies, func(f family) bool { return f.schemas && f.isSource(base) })
}

func isSchema(base string) bool { return path.Ext(base) == ".json" }

func (l *leftovers) planSchemas(f family, entries *common.Entries, srcs []string) (plan *groupPlan, checked []string) {
	existing := common.ExistingRule(l.args.File, f.kind, f.target)
	plan = l.newGroupPlan(schemaFiles, entries, existing)
	listed, labelled := map[string]bool{}, map[string]bool{}
	if existing != nil {
		for _, name := range common.ListedFiles(l.args, existing, "srcs") {
			listed[name] = true
		}
		for _, entry := range existing.AttrStrings("schemas") {
			if target := common.CanonicalLabel(plan.from, entry); target.Repo == "" {
				labelled[path.Join(target.Pkg, target.Name)] = true
			}
		}
	}
	needed := map[string]bool{}
	take := func(name string) bool {
		file := path.Join(l.args.Rel, name)
		named := l.schemasOf(file)
		plan.known = plan.known && named.complete
		for _, schema := range named.files {
			if pkg := l.packageOf(schema); pkg != l.args.Rel && !labelled[schema] && !plan.byHand[schema] && !listed[name] && !l.canGroup(schemaFiles, schema) {
				common.NoticeForeignSchema(file, label.New("", pkg, nameIn(pkg, schema)).String())
				return false
			}
		}
		for _, schema := range named.files {
			needed[schema] = true
		}
		for _, absent := range named.missing {
			if !labelled[absent.schema] && !listed[path.Base(absent.schema)] && !l.generated(absent.schema) {
				l.rep.Fail(common.InPackage(l.args.Rel), "%s: %s names the schema %s, which does not exist; create it, correct the path, or list the label that builds it in schemas", languageName, absent.from, absent.schema)
			}
		}
		return true
	}
	for _, name := range srcs {
		if take(name) {
			checked = append(checked, name)
		}
	}
	for name := range listed {
		if !slices.Contains(srcs, name) && !l.couldWrite(f, name) {
			take(name)
		}
	}
	plan.list(needed)
	return plan, checked
}

func (l *leftovers) groupableSchemasOf(file string) namedFiles {
	named := l.schemasOf(file)
	return namedFiles{slices.DeleteFunc(slices.Clone(named.files), func(schema string) bool { return !l.groupable(schema) }), named.complete}
}

func (l *leftovers) generated(file string) bool {
	return slices.ContainsFunc(l.args.GenFiles, func(out string) bool { return path.Join(l.args.Rel, out) == file })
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

type missingSchema struct{ from, schema string }

type namedSchemas struct {
	namedFiles
	missing []missingSchema
}

func (l *leftovers) schemasOf(file string) namedSchemas {
	return common.Cached(l.args.Config, "schemas of", file, func() namedSchemas {
		files, missing, err := l.readSchemas(file)
		if err != nil {
			common.NoteSkipped(languageName, file, err)
		}
		return namedSchemas{namedFiles{files, err == nil}, missing}
	})
}

func (l *leftovers) readSchemas(file string) (found []string, missing []missingSchema, err error) {
	data, err := common.ReadOptional(filepath.Join(l.args.Config.RepoRoot, filepath.FromSlash(file)))
	if err != nil {
		return nil, nil, err
	}
	seen := map[string]bool{}
	var follow func(from string, refs []string, rebased bool) error
	follow = func(from string, refs []string, rebased bool) error {
		for _, ref := range refs {
			schema, inside := schemaPath(from, ref)
			if !inside || seen[schema] || !isSchema(schema) || l.gitIgnored(schema, false) {
				continue
			}
			seen[schema] = true
			if !common.IsFile(l.args.Config, schema) {
				if !rebased {
					missing = append(missing, missingSchema{from, schema})
				}
				continue
			}
			found = append(found, schema)
			next, nextRebased, readErr := schemaRefs(l.args.Config, schema)
			if readErr != nil {
				return readErr
			}
			if followErr := follow(schema, next, nextRebased); followErr != nil {
				return followErr
			}
		}
		return nil
	}
	err = follow(file, declaredSchemas(file, data), false)
	return found, missing, err
}

func schemaRefs(c *config.Config, schema string) (refs []string, rebased bool, err error) {
	data, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(schema)))
	if err != nil {
		return nil, false, err
	}
	var root any
	if json.Unmarshal(data, &root) != nil {
		return nil, false, nil
	}
	collectRefs(root, func(key, ref string) {
		if key == "$id" {
			rebased = rebased || strings.Contains(ref, "://")
			return
		}
		file, _, _ := strings.Cut(ref, "#")
		if decoded, decodeErr := url.PathUnescape(file); decodeErr == nil {
			refs = append(refs, decoded)
		}
	})
	return refs, rebased, nil
}

func collectRefs(value any, add func(key, ref string)) {
	switch value := value.(type) {
	case []any:
		for _, item := range value {
			collectRefs(item, add)
		}
	case map[string]any:
		for key, item := range value {
			if ref, text := item.(string); text && slices.Contains([]string{"$ref", "$dynamicRef", "$id", schemaKey}, key) {
				add(key, ref)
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
