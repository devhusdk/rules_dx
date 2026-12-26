package haskell

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const preludeDep = "@dx_haskell_toolchains//lib:base"

const languageName = "haskell"

var haskellKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	BinaryKind:  common.LibraryKindInfo("main_function"),
}

type haskellLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &haskellLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          haskellKinds,
		ExtraKinds:     []string{BinaryKind},
		DefsPackage:    "haskell:defs.bzl",
		ImportAttr:     "srcs",
		QualifiedIDs:   declaredModule,
		IsImportSource: isSupported,
		IsTestSource:   IsTestSource,
		IsStdLib:       IsStdLib,
		ImplicitDeps:   []string{preludeDep},
		CompileDeps:    []string{"exports", "narrowed_deps"},
		UnresolvedHint: "add a haskell_library with a matching module or an exact # gazelle:resolve haskell mapping",
		Generate:       generateRules,
	})}
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	compiled := func(file string) bool { return isSupported(file) && !isCabalSetup(file, args.RegularFiles) }
	imported := common.ImportedInDir(args, languageName, compiled, func(content []byte) []string { return Parse(content).Imports }, rep)
	return common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     func(file string) bool { return compiled(file) && !IsTestSource(file) },
		DirName:      DirTargetName,
		Parse:        Parse,
		MainRule:     BinaryKind,
		Binaries: &common.BinarySpec{
			Implicit: []string{preludeDep},
			Shared: func(_ string, parsed common.ParsedSource) bool {
				return imported(common.MustAs[string](parsed.Facts))
			},
			Make: func(r *rule.Rule, existing common.ExistingBinary, _ string, _ []byte, parsed common.ParsedSource) error {
				setMainFunction(r, existing.Rule, common.MustAs[string](parsed.Facts))
				return nil
			},
		},
		IsStdLib: IsStdLib,
		Wrap:     common.WrapImportSet,
	}, rep)
}

func isCabalSetup(file string, siblings []string) bool {
	return path.Base(file) == "Setup.hs" && slices.ContainsFunc(siblings, func(sibling string) bool {
		return path.Ext(sibling) == ".cabal" && path.Dir(sibling) == path.Dir(file)
	})
}

func setMainFunction(r, existing *rule.Rule, module string) {
	if existing != nil {
		written := existing.Attr("main_function")
		if written != nil && !strings.HasSuffix(existing.AttrString("main_function"), ".main") {
			r.SetAttr("main_function", written)
			return
		}
	}
	if module != "" && module != "Main" {
		r.SetAttr("main_function", module+".main")
	}
}

func init() { common.RegisterLanguage(NewLanguage) }
