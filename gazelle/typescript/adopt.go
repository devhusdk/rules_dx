package typescript

import (
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func adoption(args language.GenerateArgs) common.Adoption {
	return common.Adoption{
		Kinds: map[string]rule.KindInfo{
			libraryKind: typescriptKinds[libraryKind],
			testKind:    typescriptKinds[testKind],
			binaryKind:  typescriptKinds[binaryKind],
		},
		Judged: []string{"config", "declaration_srcs", "extends", "node_modules", "node_options", "package_json", "transpiler", "tsconfig"},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			compiledElsewhere := r.Attr("library") != nil
			return naming.ReadWritten(args, files, func(_ string, refs []common.ImportRef) []common.ImportRef {
				if compiledElsewhere {
					return nil
				}
				return refs
			})
		},
	}
}
