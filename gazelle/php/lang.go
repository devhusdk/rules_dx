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
)

const languageName = "php"

const runfilesClass = `Bazel\Runfiles\Runfiles`

var phpKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo("autoload_files"),
	TestKind:    common.LibraryKindInfo(),
}

type phpLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &phpLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind},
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
	spec := l.ResolveSpecFor(c, r, from)
	external := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		if name == runfilesClass {
			return []label.Label{common.RulesDxLabel(c, "php", "runfiles")}, ""
		}
		if external == nil {
			return nil, ""
		}
		return external(name)
	}
	if names, ok := common.UnwrapImportSet(raw); ok && r.Kind() == TestKind {
		raw = common.WrapImportSet(slices.Concat(names, loadedInTests(c, ix, from.Pkg)))
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func loadedInTests(c *config.Config, ix *resolve.RuleIndex, rel string) []string {
	dev, err := nearestComposerDev(c, rel)
	if err != nil {
		return nil
	}
	var loaded []string
	for _, file := range dev.files() {
		spec := autoloadSpec(file)
		if len(ix.FindRulesByImportWithConfig(c, spec, languageName)) > 0 {
			loaded = append(loaded, spec.Imp)
		}
	}
	return loaded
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
	for _, src := range common.LocalSources(f, r, "autoload_files") {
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
	return specs
}

func filter(names []string, keep func(name string) bool) []string {
	return slices.DeleteFunc(slices.Clone(names), func(name string) bool { return !keep(name) })
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if common.OwnedByAncestor(args.Config, args.Rel, treeDirs...) {
		return language.GenerateResult{}
	}
	var pkg packageSources
	return common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language: languageName,
		Sources: func() ([]string, []string, error) {
			var err error
			if pkg, err = readPackage(args, kinds); err != nil {
				return nil, nil, err
			}
			return slices.Concat(pkg.library, pkg.support), pkg.tests, nil
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			inSupport := func(src string) bool { return slices.Contains(pkg.support, src) }
			support := filter(srcs, inSupport)
			library := filter(srcs, func(src string) bool { return !inSupport(src) })
			return slices.Concat(pkg.libraries(args, kinds, libName, library), pkg.supportLibraries(args, kinds, libName, support, len(library) > 0))
		},
		Test: func(src string) (common.PlannedRule, error) {
			return common.PlanTest(TestKind, src, TestTargetName, parseTestImports)
		},
	})
}

type packageSources struct {
	library, support, tests []string
	autoload                map[string][]string
	dev                     composerDev
}

func readPackage(args language.GenerateArgs, kinds map[string]rule.KindInfo) (packageSources, error) {
	tree := common.SourceTree{FS: dirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	inTests := make(map[string]bool)
	files := filter(args.RegularFiles, isSupported)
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
	if len(files) == 0 {
		return packageSources{}, nil
	}
	sort.Strings(files)
	dev, err := nearestComposerDev(args.Config, args.Rel)
	if err != nil {
		return packageSources{}, err
	}
	pkg := packageSources{autoload: autoloadFiles(args), dev: dev}
	owners := common.FileOwners(args, kinds)
	claimed := func(name string) bool {
		names, unnamed := owners.Names(name, TestKind)
		return unnamed || len(names) > 0
	}
	skip := handwrittenSources(owners)
	for _, autoloaded := range pkg.autoload {
		for _, name := range autoloaded {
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
		test = test && (claimed(name) || parsed[name].testCase)
		switch {
		case test && !inSrc:
			pkg.tests = append(pkg.tests, name)
		case !test && !skip[name]:
			others = append(others, name)
		}
	}
	pkg.tests = owners.WithoutHidden(pkg.tests, TestKind, TestTargetName)
	generated := make(map[string]bool, len(pkg.tests))
	for _, name := range pkg.tests {
		target, nameErr := TestTargetName(name)
		if nameErr != nil {
			return packageSources{}, nameErr
		}
		generated[target] = true
	}
	for _, name := range others {
		names, unnamed := owners.Names(name, TestKind)
		handwritten := unnamed || slices.ContainsFunc(names, func(target string) bool { return !generated[target] })
		switch {
		case !inTests[name] && len(dev.filesIn(args.Rel, []string{name})) == 0:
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
	return pkg, nil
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

func (p packageSources) libraries(args language.GenerateArgs, kinds map[string]rule.KindInfo, libName string, srcs []string) []common.PlannedRule {
	dev := p.dev.covers(args.Rel)
	parse := parseImports
	if dev {
		parse = parseTestImports
	}
	libraries := make([]common.PlannedRule, 0, 1)
	for _, split := range common.LibrarySplits(args, kinds, LibraryKind, libName, srcs) {
		library := p.plan(args, split, parse)
		if dev && common.ExistingRule(args.File, LibraryKind, split.Name) == nil {
			library.Rule.SetAttr("testonly", true)
		}
		libraries = append(libraries, library)
	}
	return libraries
}

func (p packageSources) supportLibraries(args language.GenerateArgs, kinds map[string]rule.KindInfo, libName string, srcs []string, hasLibrary bool) []common.PlannedRule {
	name := libName + supportSuffix
	existing := common.ExistingRule(args.File, LibraryKind, name)
	packageLibrary := common.ExistingRule(args.File, LibraryKind, libName)
	owners := common.FileOwners(args, kinds)
	leavesPackageLibrary := func(src string) bool {
		names, _ := owners.Names(src, LibraryKind)
		return hasLibrary && packageLibrary != nil && !packageLibrary.ShouldKeep() && slices.Equal(names, []string{libName})
	}
	moved := filter(srcs, leavesPackageLibrary)
	autoload := p.dev.filesIn(args.Rel, slices.Concat(owners.Left(srcs, LibraryKind, name), moved))
	notAutoloaded := func(src string) bool { return !slices.Contains(autoload, src) }
	moved = filter(moved, notAutoloaded)
	splits := common.LibrarySplits(args, kinds, LibraryKind, name, filter(srcs, func(src string) bool {
		return notAutoloaded(src) && !slices.Contains(moved, src)
	}))
	if len(autoload)+len(moved) > 0 {
		i := slices.IndexFunc(splits, func(split common.LibrarySplit) bool { return split.Name == name })
		if i < 0 {
			i = len(splits)
			splits = append(splits, common.LibrarySplit{Name: name})
		}
		splits[i].Srcs = slices.Sorted(slices.Values(slices.Concat(splits[i].Srcs, moved)))
	}
	libraries := make([]common.PlannedRule, 0, len(splits))
	for _, split := range splits {
		library := p.plan(args, split, parseTestImports)
		if split.Name == name {
			p.setAutoload(args, &library, autoload)
			if existing == nil {
				library.Rule.SetAttr("testonly", true)
			}
		}
		libraries = append(libraries, library)
	}
	return libraries
}

func (p packageSources) plan(args language.GenerateArgs, split common.LibrarySplit, parse func([]byte) []string) common.PlannedRule {
	library := common.PlanSources(LibraryKind, split.Name, args.Rel, split.Srcs, parse)
	p.setAutoload(args, &library, nil)
	return library
}

func (p packageSources) setAutoload(args language.GenerateArgs, library *common.PlannedRule, added []string) {
	name := library.Rule.Name()
	files := slices.Concat(p.autoload[name], added)
	if len(files) == 0 {
		return
	}
	library.Rule.SetAttr("autoload_files", common.KeepSelects(label.New(args.Config.RepoName, args.Rel, name), files))
	library.Reads = slices.Concat(library.Rule.AttrStrings("srcs"), files)
}

func autoloadFiles(args language.GenerateArgs) map[string][]string {
	out := make(map[string][]string)
	if args.File == nil {
		return out
	}
	for _, r := range args.File.Rules {
		if r.Kind() == LibraryKind {
			if files := common.ExprSources(args.File, r.Attr("autoload_files")); len(files) > 0 {
				out[r.Name()] = files
			}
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
	_, names := Parse(content)
	return names
}

func parseTestImports(content []byte) []string {
	return slices.DeleteFunc(parseImports(content), func(name string) bool { return strings.HasPrefix(name, `PHPUnit\`) })
}

var dirFS = os.DirFS

func init() { common.RegisterLanguage(NewLanguage) }
