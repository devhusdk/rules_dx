package zig

import (
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const languageName = "zig"

const cModule = "c"

const libcAttr = "link_libc"

var zigKinds = map[string]rule.KindInfo{
	LibraryKind: mainKindInfo(),
	BinaryKind:  mainKindInfo(),
	TestKind:    testKindInfo(),
}

func testKindInfo() rule.KindInfo {
	info := mainKindInfo()
	info.MergeableAttrs[dataAttr], info.MergeableAttrs[moduleAttr] = true, true
	info.SubstituteAttrs = map[string]bool{moduleAttr: true}
	return info
}

func mainKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"main"},
		NonEmptyAttrs: map[string]bool{"main": true},
		MergeableAttrs: map[string]bool{
			"deps":       true,
			"extra_srcs": true,
			"main":       true,
			"srcs":       true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
}

type zigLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &zigLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:      languageName,
		DerivesNativeDeps: true,
		LibraryKind:       LibraryKind,
		Kinds:             zigKinds,
		ExtraKinds:        []string{BinaryKind, TestKind},
		DefsPackage:       "zig:defs.bzl",
		ImportAttr:        "main",
		Identity:          func(name string) string { return name },
		IsImportSource:    isSupported,
		IsTestSource:      IsTestSource,
		IsStdLib:          IsStdLib,
		External:          "zig",
		OwnPackageFirst:   true,
		StdLibKind:        func(name, kind string) bool { return name == cModule && strings.HasPrefix(kind, "cc_") },
		UnresolvedHint:    "add a zig_library with that name or import_name, or an exact # gazelle:resolve zig mapping",
		Generate:          generateRules,
	})}
}

func (l *zigLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind || isScriptRule(r) {
		return nil
	}
	name := r.AttrString("import_name")
	if name == "" {
		name = r.Name()
	}
	return l.Indexed(r, f, []resolve.ImportSpec{{Lang: languageName, Imp: name}})
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generatePackage(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) (writtenRules, language.GenerateResult) {
	var joined span
	if slices.ContainsFunc(args.RegularFiles, isModuleSource) {
		joined = spanOf(args.Config, args.Rel)
	}
	for _, e := range joined.errs {
		common.FailRead(rep.Fail, languageName, args.Rel, e.file, e.err)
	}
	args = joined.join(args)
	parsed := make(map[string]fileFacts)
	facts := func(content []byte) fileFacts {
		f, ok := parsed[string(content)]
		if !ok {
			f = analyze(content)
			parsed[string(content)] = f
		}
		return f
	}
	script := nearestBuildScript(args, rep.Fail)
	runners := runnersOf(script, args.Rel)
	regular := args.RegularFiles
	args.RegularFiles = slices.DeleteFunc(slices.Clone(regular), func(file string) bool {
		return slices.Contains(runners.local, file)
	})
	files := readFiles(args, facts, isModuleSource)
	withTests := readFiles(args, facts, func(file string) bool { return isModuleSource(file) || isTestFile(file) })
	rules := rulesOf(args)
	inBinaries := files.onlyInBinaries(args, rules, rep)
	inLibrary := files.reachFromLibrary(inBinaries.only)
	declared := onlyModuleUnder(addedModules(script.content), script.within)
	result := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource: func(file string) bool {
			return isModuleSource(file) && !inBinaries.only[file]
		},
		DirName:     DirTargetName,
		RootHint:    func(args language.GenerateArgs) string { return rootHint(args, rep.Fail) },
		DefinesMain: func(content []byte) bool { return facts(content).main },
		MainRule:    BinaryKind,
		Binaries: &common.BinarySpec{
			MainAttr: true,
			Shared:   func(src string, _ common.ParsedSource) bool { return inLibrary[src] },
			Imports:  func(src string, _ common.ParsedSource) []string { return files.imports(src, inBinaries.loose) },
			Drops: func(binary, src string) bool {
				r := common.ExistingRule(args.File, BinaryKind, binary)
				return rules.renews(binary) && (rules.lost(r) || !files.program(r.AttrString("main"), inBinaries.loose)[src])
			},
			Make: func(r *rule.Rule, existing common.ExistingBinary, src string, _ []byte, _ common.ParsedSource) error {
				return files.setSources(args, joined, r, existing, src, inBinaries.loose)
			},
		},
		ParseImports: func(content []byte) []string { return facts(content).imports },
		IsStdLib:     func(name string) bool { return name != cModule && IsStdLib(name) },
		OrderSrcs: func(name string, sources []string, _ map[string][]byte, _ map[string]common.ParsedSource) ([]string, error) {
			if slices.Contains(sources, declared.root) {
				return rootFirst(declared.root, sources), nil
			}
			written := ""
			if existing := common.ExistingRule(args.File, LibraryKind, name); existing != nil {
				written = existing.AttrString("main")
			}
			return OrderRootFirst(name, written, sources, func(src string) bool { return files[src].main })
		},
		MakeRule: func(ruleName string, srcs []string, _ []string) *rule.Rule {
			return makeRule(LibraryKind, ruleName, srcs[0], srcs[1:])
		},
		Extend: func(r *rule.Rule, _ []string, contents map[string][]byte) error {
			refs := make(map[string][]string, len(contents))
			for src, content := range contents {
				refs[src] = facts(content).fileRefs
			}
			return joined.setFileRefs(args, r, refs)
		},
		Wrap:  common.WrapImportSet,
		Stale: rules.stale,
		Tests: &common.TestSpec{
			Kind:      TestKind,
			IsSource:  isTestFile,
			Name:      testName,
			Generated: rules.generatedTest,
			Imports:   func(src string, _ common.ParsedSource) []string { return withTests.imports(src, nil) },
			Make: func(name, src string, _ []byte, _ common.ParsedSource) (*rule.Rule, error) {
				r := rule.NewRule(TestKind, name)
				r.SetAttr("main", src)
				withTests.setTestData(args, r, src, rep)
				runners.set(r, src)
				return r, withTests.setTestSources(args, joined, r, src)
			},
		},
	}, rep)
	libc := libcRoots(script.content, script.within)
	options := buildOptions(script.content, script.within)
	for i, r := range result.Gen {
		if libc[r.AttrString("main")] {
			r.SetAttr(libcAttr, true)
		}
		result.Imports[i] = setBuildOptions(args, r, options[r.AttrString("main")], result.Imports[i])
		if r.Kind() != LibraryKind {
			continue
		}
		var name string
		if r.AttrString("main") == declared.root {
			name = declared.name
		} else {
			name = importNameBesideManifest(args, r, rep.Fail)
		}
		if name != "" && name != r.Name() {
			r.SetAttr("import_name", name)
		}
	}
	if !rep.Failed() {
		result = addUnitTests(args, files, runners, result, rep)
		result = addBuildScript(args, rules, result)
		args.RegularFiles = regular
		exportRunners(args, runners, &result)
	}
	return rules, result
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterHeldEntries(heldEntries)
	common.JudgeWrittenAttr("import_name", []string{LibraryKind}, generatedImportName)
}

func generatedImportName(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
	if _, literal := value.(*build.StringExpr); !literal {
		return false
	}
	main := r.AttrString("main")
	return main == "root.zig" || main == programRoot || main == declaredModule(args, func(common.PackageRef, string, ...any) {}).root
}
