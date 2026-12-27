package common

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

func NewWebComponentLang(name string, exts []string, parseImports func([]byte, string) []ImportRef) *SingleLang {
	kind := name + "_library"
	isSource := func(n string) bool { return HasExt(n, exts) }
	return NewSingleLang(SingleLangSpec{
		LanguageName:        name,
		LibraryKind:         kind,
		Kinds:               map[string]rule.KindInfo{kind: LibraryKindInfo()},
		DefsPackage:         name + ":defs.bzl",
		ImportAttr:          "srcs",
		Identity:            func(n string) string { return Stem(n, exts) },
		PathIdentity:        true,
		IsImportSource:      isSource,
		IsStdLib:            IsNodeBuiltin,
		Find:                componentFind(name),
		ConfigureExt:        ConfigureTSPathsExt,
		External:            "npm",
		MissingExternalHint: NpmMissingHint,
		UnresolvedHint:      "add a local one-source library or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path without extension; imports also search TypeScript and JavaScript targets)",
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			return GenerateSingleFile(args, kinds, SingleFileSpec{
				LanguageName: name,
				LibraryKind:  kind,
				IsSource:     isSource,
				TargetName:   NewWebNames(args).Of,
				ParseImports: func(content []byte, dir string) []ImportRef {
					return withDeclaredTypes(args.Config, parseImports(content, dir))
				},
				IsStdLib: IsNodeBuiltin,
				Wrap:     WrapRefImportSet,
			}, rep)
		},
	})
}

var ScriptLanguages = []string{"typescript", "javascript"}

func componentFind(lang string) func(c *config.Config, ix *resolve.RuleIndex, ref ImportRef) JSLookup {
	return func(c *config.Config, ix *resolve.RuleIndex, ref ImportRef) JSLookup {
		found := moduleSearch{
			exts:   refSetExts,
			mapped: func(name string) (JSLookup, bool) { return findMapped(c, lang, lang, name) },
			find: func(ref moduleRef, names []string) (JSLookup, bool) {
				if slices.Contains(componentExts, ref.ext) {
					component := strings.TrimPrefix(ref.ext, ".")
					return findModule(c, ix, component, component, []string{ref.root})
				}
				if !slices.Contains(JSModuleExts, ref.ext) {
					if found, ok := findModule(c, ix, lang, lang, []string{ref.root}); ok {
						return found, true
					}
				}
				return findScript(c, ix, ScriptLanguages, names)
			},
		}.run(c, moduleRef{root: ref.Root, ext: ref.ModuleExt}, ref.Relative)
		if !found.resolved() && !slices.Contains(componentExts, ref.ModuleExt) {
			found.Hint = programHint(c, ix, "typescript", ref)
		}
		return found
	}
}

func findScript(c *config.Config, ix *resolve.RuleIndex, scripts, names []string) (JSLookup, bool) {
	all := JSLookup{Matched: names[0]}
	for _, script := range scripts {
		found, _ := findModule(c, ix, script, script, names)
		if found.HasOverride {
			return found, true
		}
		all.Matches = append(all.Matches, found.Matches...)
	}
	return all, len(all.Matches) > 0
}

func ParseScriptImports(content []byte, dir string) []ImportRef {
	set := RefSet{Dir: dir}
	for _, script := range ExtractScripts(content, TopLevel) {
		Scan(script, set.Add)
	}
	return set.Refs()
}
