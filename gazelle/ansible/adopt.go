package ansible

import (
	"maps"
	"path"
	"regexp"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	word        = regexp.MustCompile(`[\w./-]+`)
	pluginFiles = regexp.MustCompile(`\b(?:lookup|query|q)\s*\(\s*[^'"\s]`)
)

func (s *scanner) mentionedNames(dir string, content []byte) []string {
	words := slices.Sorted(slices.Values(word.FindAllString(string(content), -1)))
	var names []string
	for _, w := range slices.Compact(words) {
		names = append(names, w, rolesPrefix+path.Base(w))
		for _, base := range []string{dir, s.args.Rel, ""} {
			names = append(names, pathPrefix+path.Join(base, w))
		}
	}
	return names
}

func (s *scanner) adopted(file common.SourceFile) {
	name := path.Join(s.args.Rel, file.Name)
	switch {
	case common.Excluded(s.args.Config, name) || pluginFiles.Match(file.Content):
		s.partial = true
	case isYAML(name):
		s.start(name)
	case path.Ext(name) == ".j2":
		s.template(name)
	default:
		s.partial = true
	}
}

func adoption(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter, generated map[string]bool) common.Adoption {
	owners := common.FileOwners(args, kinds)
	return common.Adoption{
		Kinds: map[string]rule.KindInfo{LibraryKind: kinds[LibraryKind]},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			s := newScanner(args, kinds, rep)
			s.listed = owners.Where(func(o common.Owner) bool {
				return o.Ours() && o.Kind == LibraryKind && o.Name != targetName && o.Name != r.Name() && o.Attr == "srcs"
			})
			for file := range generated {
				s.listed[s.local(file)] = true
			}
			for _, file := range files {
				delete(s.listed, file.Name)
			}
			var mentioned []string
			for _, file := range files {
				s.adopted(file)
				mentioned = append(mentioned, s.mentionedNames(path.Dir(path.Join(args.Rel, file.Name)), file.Content)...)
			}
			s.walk(path.Join(args.Rel, templatesDir), true, s.template)
			r.SetPrivateAttr(hintsKey, s.hints)
			return common.SourceImports{
				Imports:   common.WrapRefImportSet(s.imports()),
				Mentioned: slices.AppendSeq(mentioned, maps.Keys(s.refs)),
				Partial:   s.partial || s.failed,
			}
		},
	}
}
