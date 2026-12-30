package swift

import (
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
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
	languageName = "swift"
	importKind   = "swift_import"
)

var swiftKinds = map[string]rule.KindInfo{
	LibraryKind:  common.LibraryKindInfo(modeAttr, packageAttr),
	BinaryKind:   common.LibraryKindInfo(modeAttr, packageAttr),
	TestKind:     testKindInfo(),
	importKind:   {},
	IOSAppKind:   appKindInfo,
	MacOSAppKind: appKindInfo,
}

var manifestName = regexp.MustCompile(`^Package(@swift-\d+(\.\d+){0,2})?\.swift$`)

const (
	modeAttr     = "language_mode"
	packageAttr  = "package_name"
	programsAttr = "programs"
)

func testKindInfo() rule.KindInfo {
	info := common.LibraryKindInfo(modeAttr, packageAttr, programsAttr)
	info.ResolveAttrs[programsAttr] = true
	return info
}

var flutterModules = []string{"Flutter", "FlutterMacOS"}

type swiftLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &swiftLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          swiftKinds,
		ExtraKinds:     []string{BinaryKind, TestKind, IOSAppKind, MacOSAppKind, importKind},
		IndexKinds:     []string{importKind},
		DefsPackage:    "swift:defs.bzl",
		KindDefs:       map[string]string{IOSAppKind: appleDefs, MacOSAppKind: appleDefs, importKind: "@rules_swift//swift:swift_import.bzl"},
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		IsTestSource:   IsTestSource,
		IsStdLib:       IsStdLib,
		ShadowsStdLib:  true,
		ProvidedBy:     []string{"cc"},
		External:       "swiftpm",
		CompileDeps:    []string{"private_deps"},
		UnresolvedHint: "add a swift_library with that name or module_name, or an exact # gazelle:resolve swift mapping",
		Generate:       generateRules,
	})}
}

func (l *swiftLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	name := r.AttrString("module_name")
	switch r.Kind() {
	case LibraryKind, importKind:
		if name == "" {
			name = ModuleName(r.Name())
		}
	case BinaryKind:
		if name == "" {
			return nil
		}
		name = programImport(name)
	default:
		return nil
	}
	return l.Indexed(r, f, []resolve.ImportSpec{{Lang: languageName, Imp: name}})
}

func programImport(module string) string { return "program:" + module }

func (l *swiftLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	if set, ok := raw.(common.ImportSet); ok && r.Kind() == TestKind {
		provided := func(name string) bool {
			return len(ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: name}, languageName)) > 0
		}
		set.Names = slices.Clone(set.Names)
		for i, name := range set.Names {
			if program := programImport(name); provided(program) && !provided(name) && !common.MappedByOverride(c, languageName, name) {
				set.Names[i] = program
			}
		}
		raw = set
	}
	l.SingleLang.Resolve(c, ix, rc, r, raw, from)
	if r.Kind() == TestKind {
		setPrograms(c, ix, r, from)
	}
}

func setPrograms(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) {
	if target, ok := targetAt(c, from.Pkg); !ok || target.kind != TestKind {
		return
	}
	_, targets, _ := targetsAbove(c, from.Pkg)
	var programs []string
	for _, target := range targets.roots {
		if target.kind != BinaryKind {
			continue
		}
		spec := resolve.ImportSpec{Lang: languageName, Imp: programImport(ModuleName(target.name))}
		for _, found := range ix.FindRulesByImportWithConfig(c, spec, languageName) {
			programs = append(programs, found.Label.Rel(from.Repo, from.Pkg).String())
		}
	}
	if len(programs) == 0 {
		r.DelAttr(programsAttr)
		return
	}
	slices.Sort(programs)
	r.SetAttr(programsAttr, slices.Compact(programs))
}

const linuxMainFile = "LinuxMain.swift"

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	res := generateSources(args, kinds, rep)
	_, targets, found := targetsAbove(args.Config, args.Rel)
	for _, r := range res.Gen {
		if r.Kind() != LibraryKind && r.Kind() != BinaryKind && r.Kind() != TestKind {
			continue
		}
		switch {
		case !found:
			common.CarryAttr(args.File, r, modeAttr)
		case targets.mode != "":
			r.SetAttr(modeAttr, targets.mode)
		}
		if targets.name != "" {
			r.SetAttr(packageAttr, targets.name)
		} else {
			common.CarryAttr(args.File, r, packageAttr)
		}
	}
	return res
}

func generateSources(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if dir, missing := unlockedPackages(args.Config, args.Rel); len(missing) > 0 {
		common.NoticeSkippedFileOnce("swiftpm "+dir, path.Join(dir, manifestFile), fmt.Sprintf("depends on %s, which the root %s does not declare, so no target of this package is generated: add it to the root %s to build them", strings.Join(missing, ", "), manifestFile, manifestFile))
		return language.GenerateResult{}
	}
	reportManifest(args, rep)
	if isSnippetFolder(args) {
		return generateSnippets(args, kinds, rep)
	}
	args, _, joined := targetFolders.Join(args, kinds, languageName, rep)
	if !joined {
		return language.GenerateResult{}
	}
	requireTestFolders(args, rep)
	target, inPackage := targetAt(args.Config, args.Rel)
	if inPackage {
		args.RegularFiles = targetFiles(args, kinds, target)
	} else if _, targets, found := targetsAbove(args.Config, args.Rel); found && len(targets.roots) > 0 {
		args.RegularFiles = withoutLinuxMain(args, kinds)
	}
	parsed := parseCache{}
	entries, appKind := appEntries(args, parsed, rep)
	appMain := appMainFiles(args, parsed, rep)
	scripts := foreignSources(args, kinds, parsed, rep)
	if inPackage && appKind == "" && !slices.Contains(slices.Collect(maps.Values(appMain)), true) {
		return generateTarget(args, kinds, target, scripts, parsed, rep)
	}
	res := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource: func(file string) bool {
			return isSupported(file) && !IsTestSource(file) && !appMain[file] && !scripts[file]
		},
		DirName:     DirTargetName,
		IsEntryFile: IsEntryFile,
		IsMainFile:  func(file string) bool { return !entries[file] },
		Parse:       parsed.get,
		MainRule:    BinaryKind,
		Binaries:    &common.BinarySpec{},
		Wrap:        common.WrapImportSet,
		Tests: &common.TestSpec{
			Kind:        TestKind,
			IsSource:    func(file string) bool { return isSupported(file) && IsTestSource(file) },
			Name:        func(src string) (string, error) { return common.SnakeName(src, SupportedExts) },
			DepsRunners: []string{iosAppTestKind},
		},
	}, rep)
	var apps []*rule.Rule
	for _, r := range res.Gen {
		if r.Kind() != LibraryKind {
			continue
		}
		if appKind != "" && ownsEntry(r, entries) {
			app := appRule(appKind, r.Name())
			common.CarryAttr(args.File, app, "entry")
			apps = append(apps, app)
		}
	}
	libraries := make(map[string]bool)
	for _, r := range slices.Concat(res.Gen, res.Empty) {
		libraries[r.Name()] = r.Kind() == LibraryKind
	}
	for _, app := range apps {
		res.Gen = append(res.Gen, app)
		res.Imports = append(res.Imports, nil)
	}
	return common.MergeStaleOwned(args, res, appKinds, func(r *rule.Rule) bool {
		library, generated := strings.CutSuffix(r.Name(), appSuffix)
		return generated && libraries[library] && common.SameAttrs(args.File, r, appRule(r.Kind(), library))
	})
}

func reportManifest(args language.GenerateArgs, rep common.Reporter) {
	dir, targets, found := targetsAbove(args.Config, args.Rel)
	if !found || dir != args.Rel {
		return
	}
	if targets.err != nil {
		common.FailRead(rep.Fail, languageName, args.Rel, manifestFile, targets.err)
	}
	for _, target := range targets.computed {
		common.NoticeSkippedFile(path.Join(dir, manifestFile), fmt.Sprintf("computes the %s of target %q, so each folder of that target gets its own library: write a plain string or list of strings to get one library", strings.Join(target.computed, " and "), target.name))
	}
	for _, folder := range slices.Sorted(maps.Keys(targets.roots)) {
		if target := targets.roots[folder]; len(target.skipped) > 0 {
			common.NoticeSkippedFile(path.Join(dir, manifestFile), fmt.Sprintf("sets %s on target %q, which the generated rule does not carry: set the matching copts on it", strings.Join(target.skipped, " and "), target.name))
		}
	}
}

func targetFiles(args language.GenerateArgs, kinds map[string]rule.KindInfo, target manifestTarget) []string {
	owners := common.FileOwners(args, kinds)
	return slices.DeleteFunc(slices.Clone(args.RegularFiles), func(file string) bool {
		if !isSupported(file) || target.holds(file) {
			return false
		}
		if len(owners.Of(file)) == 0 && !manifestName.MatchString(file) {
			common.NoticeSkippedFile(path.Join(args.Rel, file), fmt.Sprintf("is in no target: %s leaves it out of target %q", manifestFile, target.name))
		}
		return true
	})
}

func withoutLinuxMain(args language.GenerateArgs, kinds map[string]rule.KindInfo) []string {
	owners := common.FileOwners(args, kinds)
	return slices.DeleteFunc(slices.Clone(args.RegularFiles), func(file string) bool {
		if file != linuxMainFile || len(owners.Of(file)) > 0 {
			return false
		}
		common.NoticeSkippedFile(path.Join(args.Rel, file), fmt.Sprintf("is in no target of %s", manifestFile))
		return true
	})
}

func generateTarget(args language.GenerateArgs, kinds map[string]rule.KindInfo, target manifestTarget, scripts map[string]bool, parsed parseCache, rep common.Reporter) language.GenerateResult {
	kind := target.kind
	if kind == LibraryKind && slices.ContainsFunc(args.RegularFiles, IsEntryFile) {
		kind = BinaryKind
	}
	owners := common.FileOwners(args, kinds)
	name, err := common.ProjectLibraryName(args)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	res := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  kind,
		IsSource: func(file string) bool {
			return isSupported(file) && !scripts[file] && !slices.ContainsFunc(owners.Of(file), func(o common.Owner) bool {
				return o.Ours() && o.Name != name
			})
		},
		DirName: DirTargetName,
		Parse:   parsed.get,
		Wrap:    common.WrapImportSet,
	}, rep)
	resources, copied := resourceAttrs(args, target, rep)
	for _, r := range res.Gen {
		old := common.ExistingRule(args.File, r.Kind(), r.Name())
		owned := old == nil || old.Attr("resources") == nil || common.IsOptionalGlob(old.Attr("resources"))
		common.SetOwnedAttr(r, old, "resources", resources, common.IsOptionalGlob)
		common.SetOwnedAttr(r, old, "copied_resources", copied, func(build.Expr) bool { return owned })
		if r.Kind() == TestKind {
			common.SetOwnedAttr(r, old, "data", fixtureData(args, target, rep), common.IsOptionalGlob)
		}
		var compatible build.Expr
		if !target.on.any() {
			compatible = target.on.value().BzlExpr()
		}
		common.SetOwnedAttr(r, old, "target_compatible_with", compatible, common.IsPlatformSelect)
		module := ModuleName(target.name)
		if r.Kind() == BinaryKind || r.Kind() == TestKind || module != ModuleName(r.Name()) {
			r.SetAttr("module_name", module)
		}
		if len(target.copts) > 0 {
			r.SetAttr("copts", target.copts)
		}
		if r.Kind() == BinaryKind && common.ShouldSetVisibility(args) {
			r.SetAttr("visibility", []string{"//visibility:public"})
		}
	}
	return res
}

func resourceAttrs(args language.GenerateArgs, target manifestTarget, rep common.Reporter) (build.Expr, build.Expr) {
	var patterns, copied []string
	for _, resource := range target.data {
		info, err := os.Stat(filepath.Join(args.Dir, resource))
		switch {
		case errors.Is(err, fs.ErrNotExist):
			common.NoticeSkippedFile(path.Join(args.Rel, resource), fmt.Sprintf("is a resource of target %q in %s, but does not exist", target.name, manifestFile))
		case err != nil:
			common.FailRead(rep.Fail, languageName, args.Rel, resource, err)
		case info.IsDir():
			patterns = append(patterns, resource+"/**")
		default:
			patterns = append(patterns, resource)
		}
		if err == nil && slices.Contains(target.copied, resource) {
			copied = append(copied, resource)
		}
	}
	if len(patterns) == 0 {
		return nil, nil
	}
	slices.Sort(patterns)
	resources := rule.ExprFromValue(rule.GlobValue{Patterns: slices.Compact(patterns), AllowEmpty: true})
	if len(copied) == 0 {
		return resources, nil
	}
	slices.Sort(copied)
	return resources, rule.ExprFromValue(slices.Compact(copied))
}

func fixtureData(args language.GenerateArgs, target manifestTarget, rep common.Reporter) build.Expr {
	var patterns []string
	for _, folder := range target.fixtures() {
		info, err := os.Stat(filepath.Join(args.Dir, folder))
		switch {
		case errors.Is(err, fs.ErrNotExist):
		case err != nil:
			common.FailRead(rep.Fail, languageName, args.Rel, folder, err)
		case info.IsDir():
			patterns = append(patterns, folder+"/**")
		}
	}
	if len(patterns) == 0 {
		return nil
	}
	slices.Sort(patterns)
	return rule.ExprFromValue(rule.GlobValue{Patterns: slices.Compact(patterns), AllowEmpty: true})
}

func inTestFixtures(c *config.Config, file string) bool {
	for dir := range common.Ancestors(path.Dir(file)) {
		if target, ok := targetAt(c, dir); ok {
			name := below(dir, file)
			return target.kind == TestKind && slices.ContainsFunc(target.fixtures(), func(folder string) bool {
				return name != folder && within(folder, name)
			})
		}
	}
	return false
}

func foreignSources(args language.GenerateArgs, kinds map[string]rule.KindInfo, parsed parseCache, rep common.Reporter) map[string]bool {
	owners := common.FileOwners(args, kinds)
	scripts, flutter, written := make(map[string]bool), false, false
	for _, file := range args.RegularFiles {
		if !isSupported(file) {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
		if !ok {
			continue
		}
		imports := parsed.get(content).Imports
		written = written || len(owners.Of(file)) > 0
		switch {
		case manifestName.MatchString(path.Base(file)) && slices.Contains(imports, "PackageDescription"):
			scripts[file] = true
		case slices.Contains(imports, "PackagePlugin"):
			scripts[file] = true
			if len(owners.Of(file)) == 0 {
				common.NoticeSkippedFile(path.Join(args.Rel, file), "is compiled by no target: it is part of a SwiftPM plugin, and only SwiftPM can build those")
			}
		case slices.ContainsFunc(flutterModules, func(module string) bool {
			return slices.Contains(imports, module) && !common.MappedByOverride(args.Config, languageName, module)
		}):
			flutter = true
		}
	}
	if !flutter || written {
		return scripts
	}
	// Why: the files of one folder are one module, so a file without the import can't be built alone either.
	for _, file := range args.RegularFiles {
		if isSupported(file) && !scripts[file] {
			scripts[file] = true
			common.NoticeSkippedFile(path.Join(args.Rel, file), "is in no target: its folder imports the Flutter framework, and the Flutter tool builds those files")
		}
	}
	return scripts
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(targetFolders)
	common.RegisterFixtureFolders(inTestFixtures)
}

func ownsEntry(r *rule.Rule, entries map[string]bool) bool {
	for _, src := range r.AttrStrings("srcs") {
		if entries[src] {
			return true
		}
	}
	return false
}
