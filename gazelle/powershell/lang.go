package powershell

import (
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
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
	LibraryKind: common.LibraryKindInfo("data"),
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
	defer common.KeepDeps(c, from, r)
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
	if len(modules) == 0 {
		modules = scriptsOfLostModules(args, conventional)
	}
	if len(modules) == 0 && len(tests) == 0 && len(planned) == 0 {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, owns(args, kinds, conventional))
	}
	var claimants []common.Claimant
	var libSrcs, libImports, libData []string
	if len(modules) > 0 {
		if nameErr != nil {
			rep.Fail(common.InPackage(args.Rel), "powershell: %s: %v", args.Rel, nameErr)
			return language.GenerateResult{}
		}
		own := make(map[string]bool, len(modules))
		for _, src := range modules {
			own[ModuleName(src)] = true
		}
		scripts, data, ok := manifestFiles(args, modules, rep)
		if !ok {
			return language.GenerateResult{}
		}
		libData = data
		if libSrcs, libImports, ok = scanSources(args, slices.Concat(modules, scripts), func(name string) bool {
			return (present[name] || strings.Contains(name, "/") && common.IsFile(args.Config, path.Join(args.Rel, name))) && !IsTestSource(name)
		}, rep); !ok {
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
	entries := common.NewEntries(args, kinds)
	if len(modules) > 0 {
		r := rule.NewRule(LibraryKind, conventional)
		r.SetAttr("srcs", libSrcs)
		entries.Set(r, "data", libData, func(entry string, kind common.EntryKind) bool {
			return kind == common.MissingEntry && isManifestData(entry)
		})
		common.MarkFixtureTestonly(args, r)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(libImports))
	}
	for i, src := range tests {
		script, ok := readScript(args, src, rep)
		if !ok {
			return language.GenerateResult{}
		}
		roots := []string{src}
		if script.Runs {
			roots = append(roots, listedScripts(args, testNames[i], present)...)
		}
		scripts, imports, ok := scanSources(args, roots, func(name string) bool { return present[name] }, rep)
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

func isManifestData(entry string) bool {
	ext := strings.ToLower(path.Ext(entry))
	return ext == ".dll" || ext == ".ps1xml"
}

func manifestFiles(args language.GenerateArgs, modules []string, rep common.Reporter) (scripts, data []string, ok bool) {
	for _, manifest := range modules {
		if !strings.HasSuffix(manifest, ManifestExt) {
			continue
		}
		script, read := readScript(args, manifest, rep)
		if !read {
			return nil, nil, false
		}
		for _, named := range script.Files {
			file, within := manifestPath(named)
			if !within {
				continue
			}
			file = path.Join(path.Dir(manifest), file)
			rel := path.Join(args.Rel, file)
			switch {
			case slices.Contains(modules, file) || IsTestSource(file) || common.Excluded(args.Config, rel):
			case !common.IsFile(args.Config, rel):
				if strings.Contains(file, "/") {
					leftOut(rel, manifest, "there is no such file")
				}
			case strings.HasPrefix(file, "../") || inSubpackage(args, file):
				leftOut(rel, manifest, "it is in another package")
			case common.GitIgnored(args.Config, rel, false, languageName, rep.Fail):
				leftOut(rel, manifest, "git ignores it")
			case path.Ext(file) == scriptExt:
				scripts = append(scripts, file)
			default:
				data = append(data, file)
			}
		}
	}
	data = slices.Compact(slices.Sorted(slices.Values(data)))
	return slices.Compact(slices.Sorted(slices.Values(scripts))), data, true
}

func manifestPath(named string) (string, bool) {
	if cut, ok := cutScriptRoot(named); ok {
		named = cut
	}
	named = strings.ReplaceAll(named, `\`, "/")
	if named == "" || strings.HasPrefix(named, "/") || strings.ContainsAny(named, "*?$`:") {
		return "", false
	}
	return path.Clean(named), true
}

func inSubpackage(args language.GenerateArgs, file string) bool {
	for dir := path.Dir(file); dir != "."; dir = path.Dir(dir) {
		if common.IsPackage(args.Config, path.Join(args.Rel, dir)) {
			return true
		}
	}
	return false
}

func leftOut(rel, manifest, why string) {
	common.NoteSkipped(languageName, rel, fmt.Errorf("%s names it, but %s", manifest, why))
}

func listedScripts(args language.GenerateArgs, test string, present map[string]bool) []string {
	r := common.ExistingRule(args.File, TestKind, test)
	if r == nil {
		return nil
	}
	return slices.DeleteFunc(common.LocalSources(args.File, r, "data"), func(name string) bool {
		return !isScript(name) || !present[name]
	})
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
		if isModuleFile(file) {
			loadedFiles, listed := loadedScripts(args, file, script, rep)
			if !listed {
				return nil, nil, false
			}
			for _, loaded := range loadedFiles {
				if !found[loaded] {
					found[loaded] = true
					queue = append(queue, loaded)
				}
			}
		}
		for _, sibling := range script.Siblings {
			helper := path.Join(path.Dir(file), sibling)
			if found[helper] || !joins(helper) {
				continue
			}
			found[helper] = true
			queue = append(queue, helper)
		}
	}
	return slices.Sorted(maps.Keys(found)), slices.Sorted(maps.Keys(set)), true
}

func loadedScripts(args language.GenerateArgs, module string, script Script, rep common.Reporter) ([]string, bool) {
	var out []string
	otherPackage := func(rel string) bool {
		return common.IsPackage(args.Config, rel) || common.Excluded(args.Config, rel)
	}
	for _, folder := range script.Folders {
		root := path.Join(args.Rel, path.Dir(module), folder.Path)
		if otherPackage(root) {
			continue
		}
		err := common.WalkFollow(os.DirFS(args.Config.RepoRoot), root, func(rel string, dir bool) error {
			switch {
			case dir:
				if !folder.Recurse || otherPackage(rel) {
					return fs.SkipDir
				}
			case path.Ext(rel) == scriptExt && !IsTestSource(rel) && !common.Excluded(args.Config, rel) && !common.GitIgnored(args.Config, rel, false, languageName, rep.Fail):
				out = append(out, strings.TrimPrefix(strings.TrimPrefix(rel, args.Rel), "/"))
			}
			return nil
		})
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "powershell: %s: read %s, which %s dot-sources: %v", args.Rel, root, module, err)
			return nil, false
		}
	}
	return out, true
}

func readScript(args language.GenerateArgs, file string, rep common.Reporter) (Script, bool) {
	_, script, ok := readContent(args, file, rep)
	return script, ok
}

func readContent(args language.GenerateArgs, file string, rep common.Reporter) ([]byte, Script, bool) {
	content, err := common.ReadText(filepath.Join(args.Dir, file))
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "powershell: %s: read %s: %v", args.Rel, file, err)
		return nil, Script{}, false
	}
	return content, ParseScript(content, strings.HasSuffix(file, ManifestExt)), true
}

func init() { common.RegisterLanguage(NewLanguage) }

func scriptsOfLostModules(args language.GenerateArgs, name string) []string {
	if args.File == nil {
		return nil
	}
	for _, r := range args.File.Rules {
		if r.Kind() != LibraryKind || r.Name() != name {
			continue
		}
		srcs := common.LocalSources(args.File, r, "srcs")
		gone := func(src string) bool { return !common.IsFile(args.Config, path.Join(args.Rel, src)) }
		if !slices.ContainsFunc(srcs, func(src string) bool { return isModuleFile(src) && gone(src) }) {
			return nil
		}
		return slices.DeleteFunc(srcs, func(src string) bool { return gone(src) || !isLibrarySource(src) })
	}
	return nil
}
