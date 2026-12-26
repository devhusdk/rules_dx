package lua

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func adoption(args language.GenerateArgs) common.Adoption {
	return common.Adoption{
		Kinds:  luaKinds,
		Judged: []string{"import_prefix", "strip_import_prefix"},
		Also: func(r *rule.Rule) []string {
			if r.Kind() != TestKind || r.Attr("main") != nil {
				return nil
			}
			main := mainOf(args.File, r, args.RegularFiles)
			if !slices.Contains(args.RegularFiles, main) {
				return nil
			}
			return []string{main}
		},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			return common.ReadNames(files, func(file common.SourceFile) (declares, imports []string, known bool) {
				if name, ok := ModuleName(args.Rel, file.Name, r.AttrString("strip_import_prefix"), r.AttrString("import_prefix")); ok {
					declares = []string{name}
				}
				return declares, ParseImports(file.Content), isSupported(file.Name)
			})
		},
	}
}
