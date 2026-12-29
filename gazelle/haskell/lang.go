package haskell

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const (
	languageName = "haskell"
	basePackage  = "base"
	bootPackage  = "haskell/lib"
	ecosystem    = "cabal"
)

var haskellKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	BinaryKind:  common.LibraryKindInfo("main_function"),
	TestKind:    common.LibraryKindInfo("main_function"),
	CabalPathsKind: {
		MatchAttrs:     []string{"src"},
		MergeableAttrs: map[string]bool{"src": true},
		NonEmptyAttrs:  map[string]bool{"src": true},
	},
}

type haskellLang struct {
	*common.SingleLang
}

func (l *haskellLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	if r.Kind() == CabalPathsKind {
		return
	}
	spec := l.ResolveSpecFor(c, r, from)
	spec.Implicit = []string{common.RulesDxLabel(c, bootPackage, basePackage).Rel(from.Repo, from.Pkg).String()}
	locked := spec.External
	spec.External = func(module string) ([]label.Label, string) {
		found, hint := locked(module)
		found = preferDeclared(c, from.Pkg, found)
		if boot, ok := bootLibrary(c, module); ok && len(found) == 0 {
			return []label.Label{boot}, ""
		}
		if len(found) == 0 && strings.HasPrefix(module, cabalPathsPrefix) {
			return nil, cabalPathsHint
		}
		return found, hint
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func NewLanguage() language.Language {
	l := &haskellLang{}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          haskellKinds,
		ExtraKinds:     []string{BinaryKind, TestKind, CabalPathsKind},
		IndexKinds:     []string{CabalPathsKind},
		DefsPackage:    "haskell:defs.bzl",
		ImportAttr:     "srcs",
		QualifiedIDs:   declaredModule,
		IsImportSource: isSupported,
		IsTestSource:   IsTestSource,
		SharedTests:    true,
		IsStdLib:       IsStdLib,
		CompileDeps:    []string{"exports", "narrowed_deps"},
		UnresolvedHint: "add a haskell_library with a matching module or an exact # gazelle:resolve haskell mapping, for example # gazelle:resolve haskell <module> @" + common.HubName(ecosystem) + "//:<package>",
		External:       ecosystem,
		Generate:       generateRules,
		Resolve:        l.Resolve,
	})
	return l
}

var moduleFile = regexp.MustCompile(`^` + moduleName + `$`)

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	args, _, joined := sourceRoots.Join(args, kinds, languageName, rep)
	if !joined {
		return language.GenerateResult{}
	}
	if err := nearestPackage(args.Config, args.Rel).err; err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %v", languageName, err)
		return language.GenerateResult{}
	}
	setups := cabalSetups(args, rep)
	compiled := func(file string) bool { return isSupported(file) && !setups[file] && buildable(args.Dir, file) }
	imported := importedElsewhere(args, rep)
	owners := common.FileOwners(args, kinds)
	shared := sharedTests(args, owners, imported, rep)
	tests := testSources(args)
	drivers := discoverDrivers(args, compiled, tests, rep)
	noticeUnrunTests(args, owners, shared, drivers, tests, compiled, rep)
	requireTestFolders(args, owners, shared, compiled, rep)
	result := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     func(file string) bool { return compiled(file) && (!tests(file) || shared[file]) },
		IsMainFile:   func(file string) bool { return !tests(file) },
		DirName:      DirTargetName,
		Parse:        Parse,
		MainRule:     BinaryKind,
		Binaries: &common.BinarySpec{
			LibraryByImport: true,
			Derived:         isBootLibrary,
			Generated: func(attr string, value build.Expr) bool {
				return attr == "main_function" || attr == optionsAttr && fromCabalOptions(args, nil, value)
			},
			Shared: func(file string, parsed common.ParsedSource) bool {
				return imported(common.MustAs[string](parsed.Facts), file)
			},
			Make: func(r *rule.Rule, existing common.ExistingBinary, _ string, _ []byte, parsed common.ParsedSource) error {
				setMainFunction(r, existing.Rule, common.MustAs[string](parsed.Facts))
				return nil
			},
		},
		Tests:    testSpec(args, shared, drivers, compiled, tests, rep),
		IsStdLib: IsStdLib,
		Declares: ParseModule,
		Wrap:     common.WrapImportSet,
	}, rep)
	addBootFiles(args, result.Gen)
	setCabalOptions(args, result.Gen)
	addCabalPaths(args, &result, rep)
	return result
}

func buildable(dir, file string) bool {
	if moduleFile.MatchString(Identity(path.Base(file))) {
		return true
	}
	content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(file)))
	return err != nil || Parse(content).Main
}

func addBootFiles(args language.GenerateArgs, gen []*rule.Rule) {
	for _, r := range gen {
		srcs := r.AttrStrings("srcs")
		boots := []string{}
		for _, src := range srcs {
			boot := src + bootSuffix
			if slices.Contains(args.RegularFiles, boot) {
				boots = append(boots, boot)
			}
		}
		if len(boots) > 0 {
			r.SetAttr("srcs", slices.Sorted(slices.Values(slices.Concat(srcs, boots))))
		}
	}
}

func cabalSetups(args language.GenerateArgs, rep common.Reporter) map[string]bool {
	setups := make(map[string]bool)
	for _, file := range args.RegularFiles {
		if path.Base(file) != "Setup.hs" {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
		if !ok {
			continue
		}
		if module := ParseModule(content); module != "" && module != "Main" {
			continue
		}
		setups[file] = besideCabalFile(file, args.RegularFiles) || slices.ContainsFunc(Parse(content).Imports, isCabalModule)
	}
	return setups
}

func besideCabalFile(file string, siblings []string) bool {
	return slices.ContainsFunc(siblings, func(sibling string) bool {
		return path.Ext(sibling) == cabalExt && path.Dir(sibling) == path.Dir(file)
	})
}

func isCabalModule(name string) bool {
	return name == "Distribution.Simple" || strings.HasPrefix(name, "Distribution.Simple.")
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

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
	common.RegisterWrittenAttr(optionsAttr, []string{LibraryKind, BinaryKind, TestKind}, fromCabalOptions)
	common.RegisterWrittenAttr(mainFileAttr, []string{TestKind}, namesASource)
	common.RegisterWrittenAttr(toolsAttr, []string{TestKind}, isDiscoverTool)
}
