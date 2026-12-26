package lua

import (
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	requireArg  = regexp.MustCompile(`\brequire\b\s*[(,]?\s*("[^"\n]*"|'[^'\n]*'|\[\[[^\]]*\]\])?\s*(\.\.|:)?`)
	fileLoader  = regexp.MustCompile(`\b(?:dofile|loadfile|searchpath|searchers|loaders)\b`)
	slashedName = regexp.MustCompile(`[\w.-]*(?:[/\\]+[\w.-]+)+`)
)

func loadsComputed(content []byte) bool {
	return fileLoader.Match(content) || slices.ContainsFunc(requireArg.FindAllSubmatch(content, -1), func(match [][]byte) bool {
		return len(match[1]) == 0 || len(match[2]) > 0
	})
}

func slashedModules(content []byte) []string {
	var names []string
	for _, word := range slashedName.FindAllString(string(content), -1) {
		parts := strings.FieldsFunc(strings.TrimSuffix(word, sourceExt), func(r rune) bool { return r == '/' || r == '\\' })
		names = append(names, strings.Join(slices.DeleteFunc(parts, func(part string) bool { return part == "." }), "."))
	}
	return names
}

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
			return common.ReadNames(files, func(file common.SourceFile) common.SourceNames {
				if !isSupported(file.Name) {
					return common.SourceNames{Partial: true}
				}
				names := common.SourceNames{
					Imports: ParseImports(file.Content), Mentioned: slashedModules(file.Content), Partial: loadsComputed(file.Content),
				}
				if name, ok := ModuleName(args.Rel, file.Name, r.AttrString("strip_import_prefix"), r.AttrString("import_prefix")); ok {
					names.Declares = []string{name}
				}
				return names
			})
		},
	}
}
