package ruby

import (
	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const languageName = "ruby"

var rubyKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	BinaryKind:  common.LibraryKindInfo(),
	TestKind:    common.LibraryKindInfo(),
}

type rubyLang struct{ *common.SingleLang }

func NewLanguage() language.Language {
	return &rubyLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          rubyKinds,
		ExtraKinds:     []string{BinaryKind, TestKind},
		DefsPackage:    "ruby:defs.bzl",
		ImportAttr:     "srcs",
		Identity:       ClassIdentity,
		IsImportSource: isSupported,
		IsTestSource:   IsTestSource,
		IsStdLib:       IsStdLib,
		External:       "ruby",
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})}
}

func (l *rubyLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !isSupported(src) || IsTestSource(src) {
			continue
		}
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: LoadPath(pkg, src)},
			resolve.ImportSpec{Lang: languageName, Imp: RelativeKey(pkg, src)})
	}
	return specs
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	required := common.ImportedInDir(args, languageName, isSupported, func(content []byte) []string { return requiredFiles(content, args.Rel) }, rep)
	return common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     func(name string) bool { return isSupported(name) && !IsTestSource(name) },
		DirName:      DirTargetName,
		MainRule:     BinaryKind,
		Binaries: &common.BinarySpec{
			Shared: func(src string, _ common.ParsedSource) bool {
				return required(RelativeKey(args.Rel, src)) || required(LoadPath(args.Rel, src))
			},
			Make: func(r *rule.Rule, existing common.ExistingBinary, src string, _ []byte, _ common.ParsedSource) error {
				if existing.Rule == nil {
					r.SetAttr("main", src)
				}
				return nil
			},
		},
		Parse:    func(c []byte) common.ParsedSource { return Parse(c, args.Rel) },
		IsStdLib: IsStdLib,
		Wrap:     common.WrapImportSet,
		Tests: &common.TestSpec{
			Kind:     TestKind,
			IsSource: func(name string) bool { return isSupported(name) && IsTestSource(name) },
			Name:     func(src string) (string, error) { return common.SnakeName(src, SupportedExts) },
		},
		OwnsByName: true,
	}, rep)
}

func init() { common.RegisterLanguage(NewLanguage) }
