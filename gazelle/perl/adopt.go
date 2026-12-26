package perl

import (
	"path"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func adoption(args language.GenerateArgs) common.Adoption {
	return common.Adoption{
		Kinds: perlKinds,
		Read: func(_ *rule.Rule, files []common.SourceFile) common.SourceImports {
			return common.ReadNames(files, func(file common.SourceFile) (declares, imports []string, known bool) {
				switch path.Ext(file.Name) {
				case testExt, scriptExt:
					known = true
				case "":
					known = perlInterpreter.MatchString(common.Shebang(file.Content))
				default:
					known = isSupported(file.Name)
					declares = []string{ModuleName(args.Rel, file.Name)}
				}
				return declares, ParseImports(file.Content), known
			})
		},
	}
}
