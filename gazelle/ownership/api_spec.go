package ownership

import (
	"bytes"
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"go.yaml.in/yaml/v3"
)

const (
	apiSpecRefs = "refs"
	apiSpecData = "data"
)

var remoteRef = regexp.MustCompile(`^(?:[A-Za-z][A-Za-z0-9+.-]*:|/)`)

func planAPISpec(args language.GenerateArgs, r *rule.Rule, rep common.Reporter) {
	roots := common.LocalSources(args.File, r, "srcs")
	var refs, data []string
	seen := map[string]bool{}
	for _, root := range roots {
		seen[root] = true
	}
	for queue := slices.Clone(roots); len(queue) > 0; queue = queue[1:] {
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, queue[0])
		if !ok {
			continue
		}
		for _, ref := range refTargets(content) {
			file := path.Join(path.Dir(queue[0]), ref)
			if seen[file] || !ownFile(args, file, rep) {
				continue
			}
			seen[file] = true
			if isAPISpecName(file) {
				refs, queue = append(refs, file), append(queue, file)
			} else {
				data = append(data, file)
			}
		}
	}
	entries := common.NewEntries(args, map[string]rule.KindInfo{r.Kind(): common.LibraryKindInfo(apiSpecRefs, apiSpecData)})
	for attr, files := range map[string][]string{apiSpecRefs: refs, apiSpecData: data} {
		slices.Sort(files)
		entries.Set(r, attr, files, common.OwnsFileRef(r.AttrStrings("srcs")))
	}
}

func refTargets(content []byte) []string {
	var out []string
	var walk func(node *yaml.Node)
	walk = func(node *yaml.Node) {
		for i, child := range node.Content {
			if node.Kind == yaml.MappingNode && i%2 == 1 && node.Content[i-1].Value == "$ref" && child.Kind == yaml.ScalarNode {
				file, _, _ := strings.Cut(child.Value, "#")
				if file != "" && !remoteRef.MatchString(file) {
					out = append(out, file)
				}
			}
			walk(child)
		}
	}
	decoder := yaml.NewDecoder(bytes.NewReader(content))
	for {
		var document yaml.Node
		if decoder.Decode(&document) != nil {
			return out
		}
		walk(&document)
	}
}

func ownFile(args language.GenerateArgs, file string, rep common.Reporter) bool {
	rel := path.Join(args.Rel, file)
	if !inRepository(file) || !common.IsFile(args.Config, rel) || common.Excluded(args.Config, rel) || common.GitIgnored(args.Config, rel, false, languageName, rep.Fail) {
		return false
	}
	for dir := path.Dir(file); dir != "."; dir = path.Dir(dir) {
		if common.IsPackage(args.Config, path.Join(args.Rel, dir)) {
			return false
		}
	}
	return true
}
