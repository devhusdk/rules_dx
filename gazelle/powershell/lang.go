package powershell

import (
	"maps"
	"path/filepath"
	"slices"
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

const (
	coverageModule         = "DxCoverage"
	runfilesModule         = "BazelRunfiles"
	upstreamRunfilesModule = "Runfiles"
)

const UnresolvedHint = "add a powershell_library that owns that module, the module to PSGallery.requirements.psd1, or an exact # gazelle:resolve powershell mapping; module names match case-sensitively"

var pwshKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	BinaryKind:  common.LibraryKindInfo(),
	TestKind: {
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"data": true,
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
	l := &pwshLang{}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind, BinaryKind},
		Kinds:          pwshKinds,
		DefsPackage:    "powershell:defs.bzl",
		ImportAttr:     "srcs",
		External:       "powershell",
		Identity:       ModuleName,
		IsImportSource: isModuleFile,
		Places:         isLibraryOrTest,
		IsStdLib:       IsStdLib,
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
		Resolve:        l.Resolve,
	})
	return l
}

func (l *pwshLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	external := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		if name == coverageModule {
			return []label.Label{common.RulesDxLabel(c, "powershell", "dx_coverage")}, ""
		}
		if name == runfilesModule {
			return []label.Label{common.RulesDxLabel(c, "powershell", "runfiles")}, ""
		}
		if name == upstreamRunfilesModule {
			return []label.Label{common.ModuleLabel(c, "rules_powershell", "powershell/runfiles", "runfiles")}, ""
		}
		if external == nil {
			return nil, ""
		}
		return external(name)
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func isLibraryOrTest(src string) bool { return isLibrarySource(src) || IsTestSource(src) }

func isModuleFile(src string) bool {
	return strings.HasSuffix(src, ModuleExt) || strings.HasSuffix(src, ManifestExt)
}

func (l *pwshLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	seen := make(map[string]bool)
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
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
	if f != nil {
		if names, known := l.loadedCommands(c, r, f); known {
			provided := slices.Clone(specs)
			for _, name := range names {
				provided = append(provided, resolve.ImportSpec{Lang: languageName, Imp: name})
			}
			l.Indexed(r, f, provided)
		}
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
	programs, scanned := packagePrograms(args, present, rep)
	if !scanned {
		return language.GenerateResult{}
	}
	planned := planPrograms(args, kinds, programs)
	owners := common.FileOwners(args, kinds)
	written := newAdopter(args, owners, rep)
	rep.Adopt(written.adoption())
	unkept := owners.WithoutKept(args.File)
	conventional, nameErr := common.PackageTargetName(args)
	unread := owners.Unread(LibraryKind, conventional)
	modules = slices.DeleteFunc(modules, func(src string) bool {
		names, unnamed := owners.Names(src, LibraryKind)
		left, _ := unkept.Names(src, LibraryKind)
		return len(left) == 0 && (unread || unnamed || len(names) > 0)
	})
	tests = slices.DeleteFunc(owners.WithoutHidden(tests, TestKind, TestTargetName), func(src string) bool {
		name, err := TestTargetName(src)
		return err == nil && len(owners.NotHeld([]string{src}, TestKind, name)) == 0
	})
	modules = written.place(modules, conventional, unkept)
	if len(modules) == 0 && len(tests) == 0 && len(planned) == 0 {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, owns(args, kinds, conventional))
	}
	var claimants []common.Claimant
	var libSrcs, libImports []string
	if len(modules) > 0 {
		if nameErr != nil {
			rep.Fail(common.InPackage(args.Rel), "powershell: %s: %v", args.Rel, nameErr)
			return language.GenerateResult{}
		}
		own := make(map[string]bool, len(modules))
		for _, src := range modules {
			own[ModuleName(src)] = true
		}
		var ok bool
		if libSrcs, libImports, ok = scanSources(args, modules, func(name string) bool { return present[name] && !IsTestSource(name) }, rep); !ok {
			return language.GenerateResult{}
		}
		libImports = slices.DeleteFunc(libImports, func(name string) bool { return own[name] })
		claimants = append(claimants, common.Claimant{Name: conventional, Source: args.Rel, Kind: LibraryKind})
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
	binaries, kept := common.ProgramClaims(planned)
	claimants = common.YieldClaims(args, languageName, append(claimants, binaries...))
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "powershell: %s: %v; rename the handwritten rule or add # gazelle:exclude for this directory", args.Rel, err)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	if len(modules) > 0 {
		r := rule.NewRule(LibraryKind, conventional)
		r.SetAttr("srcs", libSrcs)
		common.MarkFixtureTestonly(args, r)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(libImports))
	}
	entries := common.NewEntries(args, kinds)
	for i, src := range tests {
		scripts, imports, ok := scanSources(args, []string{src}, func(name string) bool { return present[name] }, rep)
		if !ok {
			return language.GenerateResult{}
		}
		r := rule.NewRule(TestKind, testNames[i])
		r.SetAttr("srcs", []string{src})
		helpers := slices.DeleteFunc(scripts, func(name string) bool { return name == src })
		entries.Set(r, "data", helpers, func(entry string, kind common.EntryKind) bool {
			return kind == common.MissingEntry && strings.HasSuffix(entry, scriptExt)
		})
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(imports))
	}
	for _, p := range kept() {
		imports, ok := scriptImports(args, p.Reads, rep)
		if !ok {
			return language.GenerateResult{}
		}
		common.MarkFixtureTestonly(args, p.Rule)
		result.Gen = append(result.Gen, p.Rule)
		result.Imports = append(result.Imports, common.WrapImportSet(imports))
	}
	return common.MergeStaleOwned(args, result, kinds, owns(args, kinds, append(testNames, conventional)...))
}

func owns(args language.GenerateArgs, kinds map[string]rule.KindInfo, names ...string) func(*rule.Rule) bool {
	lost := common.LostRule(args, kinds, func(file string) bool { return strings.HasSuffix(file, ModuleExt) }, func(r *rule.Rule, files []string) bool {
		name, err := common.PackageTargetName(args)
		return r.Kind() == LibraryKind && err == nil && r.Name() == name && common.AllMatch(files, isLibrarySource)
	})
	lostProgram := common.LostProgram(args, kinds)
	return func(r *rule.Rule) bool {
		if r.Kind() == BinaryKind {
			return Owns(r) && lostProgram(r)
		}
		return Owns(r) && (slices.Contains(names, r.Name()) || !common.HasSourceOnDisk(args, r)) || lost(r)
	}
}

func scanSources(args language.GenerateArgs, roots []string, joins func(name string) bool, rep common.Reporter) (srcs, imports []string, ok bool) {
	found := make(map[string]bool, len(roots))
	queue := slices.Clone(roots)
	for _, src := range roots {
		found[src] = true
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
			set[name] = true
		}
		for _, helper := range script.Siblings {
			if found[helper] || !joins(helper) {
				continue
			}
			found[helper] = true
			queue = append(queue, helper)
		}
	}
	return slices.Sorted(maps.Keys(found)), slices.Sorted(maps.Keys(set)), true
}

func readScript(args language.GenerateArgs, file string, rep common.Reporter) (Script, bool) {
	_, script, ok := readContent(args, file, rep)
	return script, ok
}

func readContent(args language.GenerateArgs, file string, rep common.Reporter) ([]byte, Script, bool) {
	content, err := common.ReadSource(filepath.Join(args.Dir, file))
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "powershell: %s: read %s: %v", args.Rel, file, err)
		return nil, Script{}, false
	}
	return content, ParseScript(content, strings.HasSuffix(file, ManifestExt)), true
}

func init() { common.RegisterLanguage(NewLanguage) }
