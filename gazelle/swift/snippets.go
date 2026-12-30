package swift

import (
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	snippetFolder       = "Snippets"
	topLevelCodeFeature = "swift.top_level_code"
)

func isSnippetFolder(args language.GenerateArgs) bool {
	dir, _, found := targetsAbove(args.Config, args.Rel)
	if _, declared := targetAt(args.Config, args.Rel); !found || declared {
		return false
	}
	below := strings.TrimPrefix(strings.TrimPrefix(args.Rel, dir), "/")
	first, _, _ := strings.Cut(below, "/")
	return first == snippetFolder
}

func generateSnippets(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	parsed := parseCache{}
	return common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     isSupported,
		DirName:      DirTargetName,
		Parse: func(content []byte) common.ParsedSource {
			source := parsed.get(content)
			source.Main = true
			return source
		},
		MainRule: BinaryKind,
		Binaries: &common.BinarySpec{
			Make: func(r *rule.Rule, existing common.ExistingBinary, file string, content []byte, _ common.ParsedSource) error {
				var features build.Expr
				if !parsed.get(content).Main {
					features = rule.ExprFromValue([]string{topLevelCodeFeature})
				}
				common.SetOwnedAttr(r, existing.Rule, "features", features, isTopLevelCode)
				return nil
			},
		},
		Wrap: common.WrapImportSet,
	}, rep)
}

func isTopLevelCode(value build.Expr) bool {
	list, ok := value.(*build.ListExpr)
	if !ok || len(list.List) != 1 {
		return false
	}
	name, ok := list.List[0].(*build.StringExpr)
	return ok && name.Value == topLevelCodeFeature
}
