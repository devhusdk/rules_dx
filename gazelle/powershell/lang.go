package powershell

import (
	"path/filepath"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const runfilesModule = "BazelRunfiles"

var runfilesLabel = label.New("rules_dx", "powershell", "runfiles")

const UnresolvedHint = "add a powershell_library that owns that module, an exact # gazelle:resolve powershell mapping; module names match case-sensitively"

var pwshKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	TestKind: {
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
}

type pwshLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &pwshLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          pwshKinds,
		DefsPackage:    "powershell:defs.bzl",
		ImportAttr:     "srcs",
		Identity:       ModuleName,
		IsImportSource: isModuleFile,
		IsStdLib:       IsStdLib,
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

func (l *pwshLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw interface{}, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	external := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		if name == runfilesModule {
			return []label.Label{runfilesLabel}, ""
		}
		if external == nil {
			return nil, ""
		}
		return external(name)
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func isModuleFile(src string) bool {
	return strings.HasSuffix(src, ModuleExt) || strings.HasSuffix(src, ManifestExt)
}

func (l *pwshLang) Imports(_ *config.Config, r *rule.Rule, _ *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	seen := make(map[string]bool)
	var specs []resolve.ImportSpec
	for _, src := range r.AttrStrings("srcs") {
		if !isModuleFile(src) {
			continue
		}
		name := ModuleName(src)
		if name == "" || seen[name] {
			continue
		}
		seen[name] = true
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: name})
	}
	return specs
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	present := make(map[string]bool, len(args.RegularFiles))
	for _, name := range args.RegularFiles {
		present[name] = true
	}
	var modules, tests []string
	for _, name := range args.RegularFiles {
		switch {
		case IsTestSource(name):
			tests = append(tests, name)
		case IsModuleSource(name, present):
			modules = append(modules, name)
		}
	}
	sort.Strings(modules)
	sort.Strings(tests)
	if len(modules) == 0 && len(tests) == 0 {
		return common.MergeStaleOwned(args.File, language.GenerateResult{}, kinds, Owns)
	}
	var claimants []common.Claimant
	name := ""
	var libSrcs, libImports []string
	if len(modules) > 0 {
		own := make(map[string]bool, len(modules))
		for _, src := range modules {
			own[ModuleName(src)] = true
		}
		var ok bool
		if libSrcs, libImports, ok = scanLibrary(args, modules, present, own, rep); !ok {
			return language.GenerateResult{}
		}
		var err error
		if kept, ok := common.ExistingLibraryName(args.File, LibraryKind, libSrcs); ok {
			name = kept
		} else if name, err = common.PackageTargetName(args); err != nil {
			rep.Fail(common.InPackage(args.Rel), "powershell: %s: %v", args.Rel, err)
			return language.GenerateResult{}
		}
		claimants = append(claimants, common.Claimant{Name: name, Source: args.Rel, Kind: LibraryKind})
	}
	testNames := make([]string, len(tests))
	for i, src := range tests {
		testName, err := TestTargetName(src)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "powershell: %s: %s: %v", args.Rel, src, err)
			return language.GenerateResult{}
		}
		testNames[i] = testName
		claimants = append(claimants, common.Claimant{Name: testName, Source: filepath.ToSlash(filepath.Join(args.Rel, src)), Kind: TestKind})
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "powershell: %s: %v; rename the handwritten rule or add # gazelle:exclude for this directory", args.Rel, err)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	if len(modules) > 0 {
		r := rule.NewRule(LibraryKind, name)
		r.SetAttr("srcs", libSrcs)
		if common.FixtureTestonly(args.Config, args.Rel) {
			r.SetAttr("testonly", true)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(libImports))
	}
	for i, src := range tests {
		script, ok := readScript(args, src, rep)
		if !ok {
			return language.GenerateResult{}
		}
		r := rule.NewRule(TestKind, testNames[i])
		common.SizeSmall(r)
		r.SetAttr("srcs", []string{src})
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(script.Imports))
	}
	return common.MergeStaleOwned(args.File, result, kinds, Owns)
}

// scanLibrary returns the library sources, the modules plus every sibling
// .ps1 they dot-source or call (transitively, since a helper may load
// another), and the modules all of them import, minus the library's own.
func scanLibrary(args language.GenerateArgs, modules []string, present, own map[string]bool, rep common.Reporter) (srcs, imports []string, ok bool) {
	inLib := make(map[string]bool, len(modules))
	queue := append([]string(nil), modules...)
	for _, src := range modules {
		inLib[src] = true
	}
	set := make(map[string]bool)
	for len(queue) > 0 {
		file := queue[0]
		queue = queue[1:]
		script, read := readScript(args, file, rep)
		if !read {
			return nil, nil, false
		}
		for _, name := range script.Imports {
			if !own[name] {
				set[name] = true
			}
		}
		for _, helper := range script.Siblings {
			if inLib[helper] || !present[helper] || IsTestSource(helper) {
				continue
			}
			inLib[helper] = true
			queue = append(queue, helper)
		}
	}
	return sortedKeys(inLib), sortedKeys(set), true
}

func readScript(args language.GenerateArgs, file string, rep common.Reporter) (Script, bool) {
	content, err := common.ReadSource(filepath.Join(args.Dir, file))
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "powershell: %s: read %s: %v", args.Rel, file, err)
		return Script{}, false
	}
	return ParseScript(content, strings.HasSuffix(file, ManifestExt)), true
}

func init() { common.RegisterLanguage(NewLanguage) }
