package php

import (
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
	"github.com/bazelbuild/buildtools/build"
)

const languageName = "php"

const quotedPrefix = "quoted "

const cycleSrcsAttr = "cycle_srcs"

const sourcesSuffix = ".srcs"

const runfilesClass = `Bazel\Runfiles\Runfiles`

var phpKinds = map[string]rule.KindInfo{
	LibraryKind: libraryKindInfo(),
	TestKind:    testKindInfo(),
	BinaryKind:  kindInfo(),
}

func libraryKindInfo() rule.KindInfo {
	info := kindInfo("autoload_files")
	info.ResolveAttrs[cycleSrcsAttr] = true
	return info
}

func testKindInfo() rule.KindInfo {
	info := kindInfo(bootstrapAttr)
	info.ResolveAttrs[bootstrapAttr] = true
	return info
}

type phpLang struct {
	*common.SingleLang
	libraries map[label.Label]bool
}

func NewLanguage() language.Language {
	return &phpLang{libraries: map[label.Label]bool{}, SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind, BinaryKind},
		Kinds:          phpKinds,
		DefsPackage:    "php:defs.bzl",
		ImportAttr:     "srcs",
		External:       "composer",
		IsImportSource: isSupported,
		IsStdLib:       IsStdLib,
		QualifiedIDs:   qualifiedIDs,
		UnresolvedHint: "add a local php_library that declares the class, or a # gazelle:resolve / resolve_regexp mapping",
		Generate:       generateRules,
	})}
}

func (l *phpLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	spec := l.ResolveSpecFor(c, r, from)
	if r.Kind() == LibraryKind {
		spec.BorrowCycle = l.borrowCycle
	}
	external := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		if name == runfilesClass {
			return []label.Label{common.RulesDxLabel(c, "php", "runfiles")}, ""
		}
		if external == nil || strings.HasPrefix(name, phpunitNamespace) {
			return nil, ""
		}
		return external(name)
	}
	pest := false
	if names, ok := common.UnwrapImportSet(raw); ok {
		pest = r.Kind() == TestKind && slices.Contains(names, pestClass)
		names = resolveQuoted(c, ix, names, spec.External)
		names = slices.Concat(names, requiredFiles(c, ix, r))
		names = slices.Concat(names, laravelFiles(c, ix, from.Pkg, names))
		symfony := symfonyApp(c, ix, from.Pkg, names)
		names = slices.Concat(names, symfony.loaded)
		readToo(r, symfony.reads)
		for _, name := range symfony.packages {
			if locked, found := common.SoleLockedPackage(c, "composer", name); found {
				spec.TypesConfigs = append(spec.TypesConfigs, locked.String())
			}
		}
		switch r.Kind() {
		case TestKind:
			names = slices.Concat(names, loadedFiles(c, ix, from.Pkg, composerDev.files), resolveBootstrap(c, ix, r, from))
		case BinaryKind:
			names = slices.Concat(names, loadedFiles(c, ix, from.Pkg, composerDev.productionFiles))
		}
		if pest {
			names = append(names, loadedByPest(c, ix, r.AttrStrings("srcs"), from)...)
		}
		names = withoutLoaded(c, ix, names, spec.External)
		raw = common.WrapImportSet(names)
	}
	if r.Kind() == TestKind && !pest {
		if locked, found := common.SoleLockedPackage(c, "composer", phpunitPackage); found {
			spec.TypesConfigs = append(spec.TypesConfigs, locked.String())
		}
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
	resolveData(c, ix, r, from)
}

func resolveQuoted(c *config.Config, ix *resolve.RuleIndex, names []string, external func(name string) ([]label.Label, string)) []string {
	var out []string
	for _, name := range names {
		class, quoted := strings.CutPrefix(name, quotedPrefix)
		if quoted {
			if len(ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: class}, languageName)) > 0 {
				continue
			}
			if locked, _ := external(class); len(locked) != 1 {
				continue
			}
		}
		if !slices.Contains(out, class) {
			out = append(out, class)
		}
	}
	return out
}

func withoutLoaded(c *config.Config, ix *resolve.RuleIndex, names []string, external func(name string) ([]label.Label, string)) []string {
	return filter(names, func(name string) bool {
		if !alwaysLoaded(name) || common.MappedByOverride(c, languageName, name) ||
			len(ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: name}, languageName)) > 0 {
			return true
		}
		locked, _ := external(name)
		return len(locked) > 0
	})
}

func loadedFiles(c *config.Config, ix *resolve.RuleIndex, rel string, listed func(composerDev) []string) []string {
	dev, err := nearestComposerDev(c, rel)
	if err != nil {
		return nil
	}
	var loaded []string
	for _, file := range listed(dev) {
		spec := autoloadSpec(file)
		if len(ix.FindRulesByImportWithConfig(c, spec, languageName)) > 0 {
			loaded = append(loaded, spec.Imp)
		}
	}
	return loaded
}

func requiredFiles(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule) []string {
	plan, planned := r.PrivateAttr(dataKey).(dataPlan)
	if !planned {
		return nil
	}
	var required []string
	for _, file := range plan.requires {
		for _, spec := range []resolve.ImportSpec{fileSpec(file), autoloadSpec(file)} {
			if len(ix.FindRulesByImportWithConfig(c, spec, languageName)) > 0 {
				required = append(required, spec.Imp)
				break
			}
		}
	}
	return required
}

func fileSpec(file string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "file //" + file}
}

func autoloadSpec(file string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "autoload_files //" + file}
}

func qualifiedIDs(file string) ([]string, error) {
	content, err := common.ReadOptional(file)
	declares, _ := Parse(content)
	return declares, err
}

func (l *phpLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	specs := l.SingleLang.Imports(c, r, f)
	if r.Kind() != LibraryKind || f == nil {
		return specs
	}
	seen := make(map[string]bool, len(specs))
	for _, s := range specs {
		seen[s.Imp] = true
	}
	autoload := common.LocalSources(f, r, "autoload_files")
	listed := slices.Concat(common.LocalSources(f, r, "srcs"), autoload)
	l.libraries[label.New("", f.Pkg, r.Name())] = true
	for _, src := range common.LocalSources(f, r, "srcs") {
		if isSupported(src) {
			specs = append(specs, fileSpec(path.Join(f.Pkg, src)))
		}
	}
	for _, src := range autoload {
		specs = append(specs, autoloadSpec(path.Join(f.Pkg, src)))
		if !isSupported(src) {
			continue
		}
		ids, err := qualifiedIDs(filepath.Join(filepath.Dir(f.Path), src))
		if err != nil {
			l.FailRead(f.Pkg, src, err)
		}
		for _, id := range ids {
			if !seen[id] {
				seen[id] = true
				specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: id})
			}
		}
	}
	if len(autoload) > 0 {
		l.Indexed(r, f, nil)
	}
	for _, src := range listed {
		if file := path.Join(f.Pkg, src); isPestBootFile(file) {
			specs = append(specs, pestSpec(file))
		}
	}
	if file := bootstrapFile(c, f.Pkg); file != "" {
		for _, src := range listed {
			if path.Join(f.Pkg, src) == file {
				specs = append(specs, bootstrapSpec(file))
			}
		}
	}
	return specs
}

func (l *phpLang) borrowCycle(r *rule.Rule, from label.Label, members []label.Label) bool {
	var srcs []string
	for _, member := range members {
		if !l.libraries[member] {
			return false
		}
		sources := label.New(member.Repo, member.Pkg, member.Name+sourcesSuffix)
		srcs = append(srcs, sources.Rel(from.Repo, from.Pkg).String())
	}
	if len(srcs) == 0 {
		return false
	}
	srcs = append(srcs, r.AttrStrings(cycleSrcsAttr)...)
	slices.Sort(srcs)
	r.SetAttr(cycleSrcsAttr, slices.Compact(srcs))
	return true
}

func filter(names []string, keep func(name string) bool) []string {
	return slices.DeleteFunc(slices.Clone(names), func(name string) bool { return !keep(name) })
}

func extensionless(name string) bool { return path.Ext(name) == "" }

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	rep.Adopt(adoption(args, kinds, rep))
	args, _, ok := sourceRoots.Join(args, kinds, languageName, rep)
	if !ok {
		return language.GenerateResult{}
	}
	if common.OwnedByAncestor(args.Config, args.Rel, treeDirs...) {
		return language.GenerateResult{}
	}
	pkg := packageSources{autoload: autoloadFiles(args, kinds)}
	result := common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language:    languageName,
		ProgramKind: BinaryKind,
		Sources: func() ([]string, []string, error) {
			var err error
			if pkg, err = readPackage(args, kinds, pkg.autoload); err != nil {
				return nil, nil, err
			}
			return slices.Concat(pkg.library, pkg.support), pkg.tests, nil
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			inSupport := func(src string) bool { return slices.Contains(pkg.support, src) }
			support := filter(srcs, inSupport)
			library := filter(srcs, func(src string) bool { return !inSupport(src) })
			return slices.Concat(pkg.packageLibrary(args, kinds, libName, library), pkg.supportLibrary(args, kinds, libName, support, len(library) > 0))
		},
		Test: func(src string) (common.PlannedRule, error) {
			return planTest(args, src, pkg.testNames[src], rep)
		},
		Programs: func() ([]common.PlannedRule, error) {
			return pkg.planPrograms(args, kinds)
		},
	})
	pkg.requireTestFolders(args, rep)
	if rep.Failed() {
		return result
	}
	result = pkg.withAutoloadLibraries(args, kinds, result, rep)
	planGeneratedData(args, kinds, result.Gen, rep)
	planConfig(args, &result, rep)
	return result
}

func (p packageSources) withAutoloadLibraries(args language.GenerateArgs, kinds map[string]rule.KindInfo, result language.GenerateResult, rep common.Reporter) language.GenerateResult {
	libName, err := common.PackageLibraryName(args, languageName, kinds)
	if args.File == nil || err != nil {
		return result
	}
	entries := common.NewEntries(args, kinds)
	for _, r := range args.File.Rules {
		name := r.Name()
		autoload := p.autoload[name]
		generated := func(other *rule.Rule) bool { return other.Kind() == LibraryKind && other.Name() == name }
		ours := name == libName || name == libName+supportSuffix
		hasSources := common.HasComputedSources(r) || !common.AllMatch(common.ExprSources(args.File, r.Attr("srcs")), entries.Gone)
		stale := autoload.lost || ours && len(autoload.entries) > 0
		if r.Kind() != LibraryKind || hasSources || entries.BuiltByMacro(r) || !stale || slices.ContainsFunc(result.Gen, generated) {
			continue
		}
		if autoload.gone {
			result.Empty = append(result.Empty, rule.NewRule(LibraryKind, name))
			continue
		}
		if !ours {
			continue
		}
		library := p.plan(args, name, nil, nil)
		result.Empty = slices.DeleteFunc(result.Empty, generated)
		result.Gen = append(result.Gen, library.Rule)
		result.Imports = append(result.Imports, common.WrapImportSet(common.ReadImports(args, languageName, library.Reads, library.Parse, rep)))
	}
	return result
}

type packageSources struct {
	library, support, tests []string
	autoload                map[string]autoloadList
	dev                     composerDev
	libraryUsesSupport      bool
	programs                []string
	testNames               map[string]string
	misplaced               []string
}

type autoloadList struct {
	entries, reads []string
	lost, gone     bool
}

func readPackage(args language.GenerateArgs, kinds map[string]rule.KindInfo, autoload map[string]autoloadList) (packageSources, error) {
	tree := common.SourceTree{FS: dirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	inTests := make(map[string]bool)
	files := filter(args.RegularFiles, func(name string) bool { return isSupported(name) && !isToolConfig(name) })
	for _, dir := range treeDirs {
		found, treeErr := tree.Tree(dir, isSupported)
		if treeErr != nil {
			return packageSources{}, treeErr
		}
		for _, name := range found {
			inTests[name] = dir != srcDir
		}
		files = append(files, found...)
	}
	if len(files) == 0 && !slices.ContainsFunc(args.RegularFiles, extensionless) {
		return packageSources{autoload: autoload}, nil
	}
	sort.Strings(files)
	files = slices.Compact(files)
	dev, err := nearestComposerDev(args.Config, args.Rel)
	if err != nil {
		return packageSources{}, err
	}
	programs, err := programSources(args, dev, files)
	if err != nil {
		return packageSources{}, err
	}
	files = without(files, programs)
	pkg := packageSources{autoload: autoload, dev: dev, programs: programs}
	owners := common.FileOwners(args, kinds)
	claimed := func(name string) bool {
		names, unnamed := owners.Names(name, TestKind)
		return unnamed || len(names) > 0
	}
	skip := handwrittenSources(owners)
	for _, autoloaded := range autoload {
		for _, name := range autoloaded.reads {
			skip[path.Clean(name)] = true
		}
	}
	covered := dev.covers(args.Rel)
	parsed := make(map[string]parsedFile)
	var others []string
	for _, name := range files {
		inSrc := strings.HasPrefix(name, srcDir+"/")
		test := isTestSource(path.Base(name))
		if !inSrc && (test || inTests[name] || covered) {
			content, readErr := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(name)))
			if readErr != nil {
				return packageSources{}, readErr
			}
			parsed[name] = parseFile(content)
		}
		file := parsed[name]
		if test && inSrc {
			content, readErr := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(name)))
			if readErr != nil {
				return packageSources{}, readErr
			}
			file = parseFile(content)
			file.testCase = file.phpunit
		}
		test = test && (claimed(name) || file.holdsTests())
		if test && !common.InTestFolder(path.Dir(path.Join(args.Rel, name))) {
			pkg.misplaced = append(pkg.misplaced, name)
		}
		switch {
		case test && !inSrc:
			pkg.tests = append(pkg.tests, name)
		case !test && !skip[name]:
			others = append(others, name)
		}
	}
	pkg.tests = owners.WithoutHidden(pkg.tests, TestKind, TestTargetName)
	pkg.testNames, err = testTargetNames(pkg.tests, func(src string) []string {
		held, _ := owners.Names(src, TestKind)
		return held
	})
	if err != nil {
		return packageSources{}, err
	}
	generated := make(map[string]bool, len(pkg.testNames))
	for _, target := range pkg.testNames {
		generated[target] = true
	}
	for _, name := range others {
		names, unnamed := owners.Names(name, TestKind)
		handwritten := unnamed || slices.ContainsFunc(names, func(target string) bool { return !generated[target] })
		autoloaded := len(filesIn(dev.devFiles(), args.Rel, []string{name})) > 0
		switch {
		case !inTests[name] && (!autoloaded || !handwritten && dev.holdsTests(args.Rel)):
			pkg.library = append(pkg.library, name)
		case !handwritten:
			pkg.support = append(pkg.support, name)
		}
	}
	for _, name := range usedByOthers(pkg.tests, parsed) {
		if covered && !inTests[name] {
			pkg.library = append(pkg.library, name)
		} else {
			pkg.support = append(pkg.support, name)
		}
	}
	sort.Strings(pkg.library)
	sort.Strings(pkg.support)
	beside := filter(pkg.support, func(name string) bool { return !inTests[name] })
	pkg.libraryUsesSupport, err = importsAny(args.Dir, pkg.library, beside)
	return pkg, err
}

func (p packageSources) requireTestFolders(args language.GenerateArgs, rep common.Reporter) {
	misplaced := p.misplaced
	for _, name := range common.WrittenSources(args, TestKind) {
		if !isSupported(name) || common.InTestFolder(path.Dir(path.Join(args.Rel, name))) {
			continue
		}
		content, err := common.ReadOptional(filepath.Join(args.Dir, filepath.FromSlash(name)))
		if err != nil {
			common.FailRead(rep.Fail, languageName, args.Rel, name, err)
		}
		if content != nil && (isTestSource(path.Base(name)) || parseFile(content).holdsTests()) {
			misplaced = append(misplaced, name)
		}
	}
	slices.Sort(misplaced)
	for _, name := range slices.Compact(misplaced) {
		file := path.Join(args.Rel, name)
		rep.Fail(common.InPackage(args.Rel), "php: %s holds tests, and test files are in a tests or test folder: %s", file, common.TestFolderMove(file, testFolderTarget(file)))
	}
}

func testFolderTarget(file string) string {
	dirs := strings.Split(path.Dir(file), "/")
	for i := len(dirs) - 1; i >= 0; i-- {
		if dirs[i] == srcDir {
			dirs[i] = testDirs[0]
			return path.Join(append(dirs, path.Base(file))...)
		}
	}
	return path.Join(path.Dir(file), testDirs[0], path.Base(file))
}

func importsAny(dir string, users, used []string) (bool, error) {
	declared := make(map[string]bool)
	for _, name := range used {
		content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil {
			return false, err
		}
		declares, _ := Parse(content)
		for _, class := range declares {
			declared[class] = true
		}
	}
	if len(declared) == 0 {
		return false, nil
	}
	for _, name := range users {
		content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil {
			return false, err
		}
		if slices.ContainsFunc(parseImports(content), func(class string) bool { return declared[class] }) {
			return true, nil
		}
	}
	return false, nil
}

func usedByOthers(tests []string, parsed map[string]parsedFile) []string {
	users := make(map[string]int)
	for _, file := range parsed {
		for _, class := range file.imports {
			users[class]++
		}
	}
	return filter(tests, func(name string) bool {
		file := parsed[name]
		return slices.ContainsFunc(file.declares, func(class string) bool {
			others := users[class]
			if slices.Contains(file.imports, class) {
				others--
			}
			return others > 0
		})
	})
}

func (p packageSources) packageLibrary(args language.GenerateArgs, kinds map[string]rule.KindInfo, libName string, srcs []string) []common.PlannedRule {
	left := common.FileOwners(args, kinds).Left(srcs, LibraryKind, libName)
	autoload := filesIn(p.dev.files(), args.Rel, left)
	testonly := p.dev.covers(args.Rel) || len(filesIn(p.dev.devFiles(), args.Rel, autoload)) > 0
	return p.planLibrary(args, libName, without(left, autoload), autoload, testonly)
}

func (p packageSources) supportLibrary(args language.GenerateArgs, kinds map[string]rule.KindInfo, libName string, srcs []string, hasLibrary bool) []common.PlannedRule {
	name := libName + supportSuffix
	packageLibrary := common.ExistingRule(args.File, LibraryKind, libName)
	owners := common.FileOwners(args, kinds)
	leavesPackageLibrary := func(src string) bool {
		names, _ := owners.Names(src, LibraryKind)
		return hasLibrary && packageLibrary != nil && !packageLibrary.ShouldKeep() && slices.Equal(names, []string{libName})
	}
	own := slices.Concat(owners.Left(srcs, LibraryKind, name), filter(srcs, leavesPackageLibrary))
	slices.Sort(own)
	own = slices.Compact(own)
	autoload := filesIn(p.dev.files(), args.Rel, own)
	return p.planLibrary(args, name, without(own, autoload), autoload, !p.libraryUsesSupport)
}

func without(names, dropped []string) []string {
	return filter(names, func(name string) bool { return !slices.Contains(dropped, name) })
}

func (p packageSources) planLibrary(args language.GenerateArgs, name string, srcs, autoload []string, testonly bool) []common.PlannedRule {
	if len(srcs)+len(autoload) == 0 {
		return nil
	}
	library := p.plan(args, name, srcs, autoload)
	if testonly && common.ExistingRule(args.File, LibraryKind, name) == nil {
		library.Rule.SetAttr("testonly", true)
	}
	return []common.PlannedRule{library}
}

func (p packageSources) plan(args language.GenerateArgs, name string, srcs, added []string) common.PlannedRule {
	library := common.PlanSources(LibraryKind, name, args.Rel, srcs, parseImports)
	if len(srcs) == 0 {
		library.Rule.DelAttr("srcs")
	}
	autoload := p.autoload[name]
	if files := slices.Concat(autoload.entries, added); len(files) > 0 {
		library.Rule.SetAttr("autoload_files", common.KeepSelects(label.New(args.Config.RepoName, args.Rel, name), files))
		library.Reads = slices.Concat(srcs, autoload.reads, added)
	}
	return library
}

func autoloadFiles(args language.GenerateArgs, kinds map[string]rule.KindInfo) map[string]autoloadList {
	out := make(map[string]autoloadList)
	if args.File == nil {
		return out
	}
	entries := common.NewEntries(args, kinds)
	present := func(name string) bool { return !entries.Gone(name) }
	for _, r := range args.File.Rules {
		attr := r.Attr("autoload_files")
		all := common.ExprSources(args.File, attr)
		if r.Kind() != LibraryKind || len(all) == 0 {
			continue
		}
		list, literal := attr.(*build.ListExpr)
		kept := filter(all, present)
		out[r.Name()] = autoloadList{
			entries: kept,
			reads:   filter(common.ListedFiles(args, r, "autoload_files"), present),
			lost:    len(kept) < len(all),
			gone:    literal && len(kept) == 0 && !slices.ContainsFunc(list.List, rule.ShouldKeep),
		}
	}
	return out
}

func handwrittenSources(owners *common.Owners) map[string]bool {
	return owners.Where(func(o common.Owner) bool {
		return o.Ours() && o.Attr == "srcs" && strings.HasPrefix(o.Kind, "php_") && o.Kind != LibraryKind && o.Kind != TestKind
	})
}

func parseImports(content []byte) []string {
	file := parseFile(content)
	names := without(file.imports, file.declares)
	for _, class := range file.quoted {
		if !slices.Contains(file.imports, class) && !slices.Contains(file.declares, class) {
			names = append(names, quotedPrefix+class)
		}
	}
	return names
}

var dirFS = os.DirFS

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
}
