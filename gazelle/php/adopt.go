package php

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
	computedName = regexp.MustCompile(`\bnew\s+[$(]|\b__NAMESPACE__\b|\\\\["'{$]|\b(?:require|include)(?:_once)?\b[\s(]*(?:[$"'_]|\w+\s*[(.])`)
	namespace    = regexp.MustCompile(`\bnamespace\s+([\w\\]+)\s*[;{]`)
	name         = regexp.MustCompile(`[\p{L}\p{N}_\\]+`)
)

func mentionedNames(content []byte, imports []string) []string {
	text := strings.ReplaceAll(string(content), `\\`, `\`)
	var own []string
	for _, match := range namespace.FindAllStringSubmatch(text, -1) {
		own = append(own, match[1])
	}
	words := slices.Sorted(slices.Values(name.FindAllString(text, -1)))
	var names []string
	for _, word := range slices.Compact(words) {
		word = strings.Trim(word, `\`)
		names = append(names, word)
		for _, ns := range own {
			names = append(names, ns+`\`+word)
		}
		if alias, rest, ok := strings.Cut(word, `\`); ok && alias != "" {
			for _, imported := range imports {
				names = append(names, imported+`\`+rest)
			}
		}
	}
	return names
}

func adoption(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) common.Adoption {
	dev, err := nearestComposerDev(args.Config, args.Rel)
	holdsTests := err == nil && dev.holdsTests(args.Rel)
	ofTests := func(file string) bool {
		top, _, nested := strings.Cut(file, "/")
		return holdsTests || nested && slices.Contains(testDirs, top) || isTestSource(path.Base(file))
	}
	return common.Adoption{
		Kinds: phpKinds,
		Files: []string{"autoload_files"},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			planData(args, kinds, r, files, rep)
			return common.ReadNames(files, func(file common.SourceFile) common.SourceNames {
				if !isSupported(file.Name) {
					return common.SourceNames{Partial: true}
				}
				declares, imports := Parse(file.Content)
				if r.Kind() == TestKind || ofTests(file.Name) {
					imports = withoutPHPUnit(imports)
				}
				return common.SourceNames{
					Declares: declares, Imports: imports, Mentioned: mentionedNames(file.Content, imports), Partial: computedName.Match(file.Content),
				}
			})
		},
	}
}
