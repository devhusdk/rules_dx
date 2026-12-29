package perl

import (
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	computedName = regexp.MustCompile(`\b(?:require|do|load|load_class|load_module|require_module|try_load_class|use_module|use_package_optimistically)\b[^;{\n]*[$@]` +
		`|\buse\s+[$@]|::["'$@%{]|["'}]::`)
	moduleFile = regexp.MustCompile(`[\w./-]+\.pm\b`)
)

func mentionedFiles(rel, file string, content []byte) []string {
	var names []string
	for _, word := range moduleFile.FindAllString(string(content), -1) {
		names = append(names, ModuleName(rel, path.Join(path.Dir(file), word)))
		parts := strings.Split(strings.TrimSuffix(path.Clean(word), ".pm"), "/")
		for i := range parts {
			names = append(names, strings.Join(parts[i:], "::"))
		}
	}
	return names
}

func adoption(args language.GenerateArgs) common.Adoption {
	return common.Adoption{
		Kinds: perlKinds,
		Read: func(_ *rule.Rule, files []common.SourceFile) common.SourceImports {
			return common.ReadNames(files, func(file common.SourceFile) common.SourceNames {
				names := common.SourceNames{
					Imports: ParseImports(file.Content), Mentioned: mentionedFiles(args.Rel, file.Name, file.Content), Partial: computedName.Match(file.Content),
				}
				switch ext := path.Ext(file.Name); {
				case ext == testExt || slices.Contains(programExts, ext) || ext == "" && perlInterpreter.MatchString(common.Shebang(file.Content)):
				case isSupported(file.Name):
					names.Declares = []string{ModuleName(args.Rel, file.Name)}
				default:
					return common.SourceNames{Partial: true}
				}
				return names
			})
		},
	}
}
