package elixir

import (
	"maps"
	"path"
	"regexp"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/erlang"
)

var (
	computedModule = regexp.MustCompile(`\bModule\.(?:safe_)?concat\b|\bString\.to_(?:existing_)?atom\b|\b(?:binary|list)_to_(?:existing_)?atom\b|\bCode\.|\bapply\s*\(|\bApplication\.(?:compile_env|fetch_env|get_env|get_all_env)\b`)
	moduleWord     = regexp.MustCompile(`\b[A-Z]\w*(?:\.[A-Z]\w*)*`)
	moduleAttrs    = []string{"app_env", "app_module"}
)

func adoption() common.Adoption {
	return common.Adoption{
		Kinds:  sourceKinds,
		Judged: append([]string{"app_description", "app_name", "app_version", "elixirc_opts", "extra_apps"}, moduleAttrs...),
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			var infos []fileInfo
			out := common.ReadNames(files, func(file common.SourceFile) common.SourceNames {
				ext := path.Ext(file.Name)
				if ext == erlExt || ext == hrlExt {
					info := analyzeErlang(file.Name, erlang.PossibleNeeds(file.Content))
					infos = append(infos, info)
					return common.SourceNames{Declares: info.defs, Mentioned: slices.Collect(maps.Keys(info.refs)), Partial: true}
				}
				info := analyze(file.Content)
				infos = append(infos, info)
				return common.SourceNames{
					Declares: info.defs, Mentioned: slices.Collect(maps.Keys(info.refs)),
					Partial: ext != ".ex" && ext != ".exs" || computedModule.Match(file.Content),
				}
			})
			out.Imports = common.WrapRefImportSet(importsOf(appName(r), infos))
			for _, attr := range moduleAttrs {
				out.Mentioned = append(out.Mentioned, moduleWord.FindAllString(r.AttrString(attr), -1)...)
			}
			return out
		},
	}
}
