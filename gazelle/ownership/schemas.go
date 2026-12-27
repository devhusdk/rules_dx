package ownership

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"maps"
	"net/url"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
	"github.com/pelletier/go-toml/v2"
	"go.yaml.in/yaml/v3"
)

const (
	schemaKey       = "$schema"
	schemaFilesName = "schema_linked_files"
)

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

type schemaPlan struct {
	entries *common.Entries
	from    label.Label
	own     []string
	foreign []string
	known   bool
}

func (l *leftovers) planSchemas(f family, entries *common.Entries, srcs []string) (plan *schemaPlan, checked []string) {
	plan = &schemaPlan{entries: entries, from: label.New(l.args.Config.RepoName, l.args.Rel, ""), known: true}
	listed, labelled, byHand := map[string]bool{}, map[string]bool{}, map[string]bool{}
	if existing := common.ExistingRule(l.args.File, f.kind, f.target); existing != nil {
		for _, name := range common.ListedFiles(l.args, existing, "srcs") {
			listed[name] = true
		}
		for _, entry := range existing.AttrStrings("schemas") {
			if target := common.CanonicalLabel(plan.from, entry); target.Repo == "" {
				labelled[path.Join(target.Pkg, target.Name)] = true
			}
		}
		byHand = writtenByHand(l.args.Config, plan.from, l.args.File, existing.Attr("schemas"), schemaFilesName)
		plan.known = onlyFiles(entries, existing.Attr("srcs"))
	}
	own, foreign := map[string]bool{}, map[string]bool{}
	take := func(name string) bool {
		file := path.Join(l.args.Rel, name)
		named := l.schemasOf(file)
		plan.known = plan.known && named.complete
		inPackage := func(schema string) bool { return l.packageOf(schema) == l.args.Rel }
		for _, schema := range named.files {
			if !inPackage(schema) && !labelled[schema] && !byHand[schema] && !listed[name] && !l.canGroup(schema) {
				pkg := l.packageOf(schema)
				common.NoticeForeignSchema(file, label.New("", pkg, nameIn(pkg, schema)).String())
				return false
			}
		}
		for _, schema := range named.files {
			switch {
			case inPackage(schema):
				own[nameIn(l.args.Rel, schema)] = true
			case !byHand[schema]:
				foreign[schema] = true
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
	plan.own, plan.foreign = slices.Collect(maps.Keys(own)), slices.Collect(maps.Keys(foreign))
	return plan, checked
}

func (p *schemaPlan) resolve(c *config.Config, r *rule.Rule) {
	schemas := slices.Clone(p.own)
	grouped := make(map[string]bool)
	for _, file := range p.foreign {
		pkg, found := packageHolding(c, file)
		name := nameIn(pkg, file)
		switch {
		case found && pkg == p.from.Pkg:
			schemas = append(schemas, name)
		case found && slices.Contains(groupedFiles(c, schemaFilesName, pkg), name):
			schemas = append(schemas, label.New("", pkg, schemaFilesName).String())
			grouped[file] = true
		}
	}
	slices.Sort(schemas)
	p.entries.Set(r, "schemas", slices.Compact(schemas), func(entry string, kind common.EntryKind) bool {
		target := common.CanonicalLabel(p.from, entry)
		switch {
		case target.Repo != "":
			return false
		case kind == common.LabelEntry:
			return grouped[path.Join(target.Pkg, target.Name)] || p.known && target.Name == schemaFilesName && target.Pkg != p.from.Pkg
		}
		return p.known && (kind == common.MissingEntry || kind == common.FileEntry && path.Ext(target.Name) == ".json")
	})
}

func (l *leftovers) canGroup(schema string) bool {
	c := l.args.Config
	pkg, found := packageHolding(c, schema)
	switch {
	case !found:
		return false
	case !common.InRun(c, pkg):
		return slices.Contains(writtenGroup(c, schemaFilesName, pkg), nameIn(pkg, schema))
	}
	file := common.BuildFile(c, pkg)
	return l.groupable(schema) && (file == nil || !nameTaken(file.Rules, schemaFilesName))
}

func (l *leftovers) groupable(schema string) bool {
	return !common.Excluded(l.args.Config, schema) && !l.gitIgnored(schema, false) && !l.bazelIgnored(schema)
}

func (l *leftovers) groupableSchemasOf(file string) []string {
	return slices.DeleteFunc(slices.Clone(l.schemasOf(file).files), func(schema string) bool { return !l.groupable(schema) })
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

type namedSchemas struct {
	files    []string
	complete bool
}

func (l *leftovers) schemasOf(file string) namedSchemas {
	return common.Cached(l.args.Config, "schemas of", file, func() namedSchemas {
		files, err := l.readSchemas(file)
		if err != nil {
			common.NoteSkipped(languageName, file, err)
		}
		return namedSchemas{files, err == nil}
	})
}

func (l *leftovers) readSchemas(file string) ([]string, error) {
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
