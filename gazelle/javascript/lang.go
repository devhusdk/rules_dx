package javascript

import (
	_ "embed"
	"encoding/json"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	npmManifestFile = common.ManifestName("npm")
	npmLockFile     = common.LockName("npm")
)

const (
	languageName = "javascript"
	libraryKind  = "javascript_library"
	testKind     = "javascript_test"
	binaryKind   = "javascript_binary"
	linkKind     = "npm_link_all_packages"
	linkName     = "node_modules"
	packageKind  = common.NpmPackageKind
	packageName  = "pkg"

	qmlSourcesAttr = "qml_srcs"
)

var linkDefs = "@" + common.HubName("npm") + "//:defs.bzl"

var javascriptKinds = func() map[string]rule.KindInfo {
	kinds := common.DenoKinds()
	maps.Copy(kinds, ownKinds)
	return kinds
}()

var ownKinds = map[string]rule.KindInfo{
	libraryKind:            common.WithData(common.LibraryKindInfo()),
	testKind:               testKindInfo(),
	binaryKind:             binaryKindInfo(),
	linkKind:               {NonEmptyAttrs: map[string]bool{}},
	packageKind:            common.NpmPackageKindInfo(),
	common.NpmManifestKind: common.NpmManifestKindInfo(),
}

func testKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"srcs"},
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"srcs": true,
			"data": true,
		},
		ResolveAttrs: map[string]bool{"data": true},
	}
}

func binaryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:      []string{"main"},
		NonEmptyAttrs:   map[string]bool{"data": true},
		SubstituteAttrs: map[string]bool{"data": true},
		MergeableAttrs:  map[string]bool{"data": true, "main": true},
		ResolveAttrs:    map[string]bool{"data": true},
	}
}

func NewLanguage() language.Language { return newLang() }

func newLang() *common.SingleLang {
	return common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    libraryKind,
		NpmPackageKind: packageKind,
		ExtraKinds:     []string{testKind, binaryKind, linkKind, packageKind, common.NpmManifestKind, common.DenoLibraryKind, common.DenoTestKind},
		KindDefs: map[string]string{
			linkKind:    linkDefs,
			packageKind: "@aspect_rules_js//npm:defs.bzl",
		},
		Kinds:       javascriptKinds,
		DefsPackage: "javascript:defs.bzl",
		ImportAttr:  "srcs",
		IsImportSource: func(src string) bool {
			return isSource(src) || common.IsAssetSource(src)
		},
		Places: isSource,
		Identity: func(src string) string {
			if isSource(src) {
				return ModuleName(src)
			}
			return src
		},
		PathIdentity:        true,
		IsStdLib:            common.IsNodeBuiltin,
		Find:                common.JSFind(languageName),
		ConfigureExt:        configureExt,
		MissingExternalHint: common.NpmMissingHint,
		UnresolvedHint:      "add a local one-source library or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path, with the module extension removed, or <path>/index, and also search TypeScript targets)",
		External:            "npm",
		Generate: func(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
			return generateRules(args, rep)
		},
	})
}

const npmHubKey = "javascript:npm_hub"

func configureExt(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	common.ConfigureTSPathsExt(c, rel, f, rep)
	if locked, err := common.HasManifest(c, path.Join(rel, npmLockFile)); !locked {
		if err != nil {
			common.FailManifest(rep, err)
		}
		return
	}
	ours := c.Exts[npmHubKey] == true
	if _, set := c.KindMap[linkKind]; set && !ours {
		return
	}
	hub := common.NpmHub(c.RepoRoot, path.Join(rel, npmLockFile))
	if hub == common.HubName("npm") {
		if ours {
			delete(c.KindMap, linkKind)
			c.Exts[npmHubKey] = false
		}
		return
	}
	if c.KindMap == nil {
		c.KindMap = map[string]config.MappedKind{}
	}
	c.KindMap[linkKind] = config.MappedKind{FromKind: linkKind, KindName: linkKind, KindLoad: "@" + hub + "//:defs.bzl"}
	c.Exts[npmHubKey] = true
}

var naming = common.JSNaming{
	Language:    languageName,
	LibraryKind: libraryKind,
	TestKind:    testKind,
	Exts:        SupportedExts,
	ModuleName:  ModuleName,
	IsTest:      IsTestFile,
	IsEntry:     IsEntryFile,
	CanRun:      func(src string) bool { return isSource(src) && !IsTestFile(src) },
}

const syncState = ".cache/dx/"

func importsSyncState(ref common.ImportRef) bool {
	return ref.Relative && strings.HasPrefix(ref.Root, syncState)
}

//go:embed eslint_packages.json
var eslintPackagesJSON []byte

var eslintPackages = func() []string {
	var names []string
	if err := json.Unmarshal(eslintPackagesJSON, &names); err != nil {
		panic("eslint_packages.json: " + err.Error())
	}
	return names
}()

func shippedWithESLint(spec string) bool {
	return slices.ContainsFunc(eslintPackages, func(name string) bool {
		return spec == name || strings.HasPrefix(spec, name+"/")
	})
}

func isESLintConfig(file string, refs []common.ImportRef) bool {
	switch path.Base(file) {
	case "eslint.config.js", "eslint.config.mjs", "eslint.config.cjs":
		return true
	}
	return slices.ContainsFunc(refs, importsSyncState)
}

func madeBySync(c *config.Config, file string, rep common.Reporter) bool {
	if !common.IsFile(c, file) || !common.GitIgnored(c, file, false, languageName, rep.Fail) {
		return false
	}
	content, err := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(file)))
	return err == nil && slices.ContainsFunc(common.ParseImportRefs(content, path.Dir(file)), importsSyncState)
}

// Why: git ignores the files that `dx sync` writes, and the browser loads what importmap.php names, so no target can provide them.
func placeable(args language.GenerateArgs, file string, refs []common.ImportRef, browser map[string]bool, rep common.Reporter) []common.ImportRef {
	config := isESLintConfig(file, refs)
	refs = slices.DeleteFunc(refs, func(ref common.ImportRef) bool {
		return !ref.Relative && browser[ref.Spec] || importsSyncState(ref) || ref.Relative && madeBySync(args.Config, ref.Root+ref.ModuleExt, rep)
	})
	for i, ref := range refs {
		refs[i].Optional = ref.Optional || !ref.Relative && (config && shippedWithESLint(ref.Spec) || common.MixGivesAsset(args.Config, args.Rel, ref.Spec))
	}
	return refs
}

func generateRules(args language.GenerateArgs, rep common.Reporter) language.GenerateResult {
	browser, err := common.ImportMapNames(args.Config, args.Rel)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	rep.Adopt(adoption(args, browser, rep))
	var sources []string
	for _, name := range args.RegularFiles {
		if isSource(name) && !madeBySync(args.Config, path.Join(args.Rel, name), rep) {
			sources = append(sources, name)
		}
	}
	sort.Strings(sources)
	sources = naming.WithoutCompiled(args, sources)
	left := common.WithoutStale(args, javascriptKinds, staleRules(args))
	var result language.GenerateResult
	member, err := common.IsPnpmWorkspaceMember(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	locked, err := common.HasManifest(args.Config, path.Join(args.Rel, npmLockFile))
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	if locked && common.NpmHubReads(args.Config.RepoRoot, path.Join(args.Rel, npmLockFile)) || member {
		link := rule.NewRule(linkKind, linkName)
		result.Gen = append(result.Gen, link)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	vitest := false
	if locked || member {
		if vitest, err = common.DeclaresVitest(args.Config, args.Rel); err != nil {
			common.FailManifest(rep, err)
			return language.GenerateResult{}
		}
	}
	resolves, err := common.ResolvesThroughManifest(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	manifestDir, module, err := common.ModuleManifestDir(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	if args.Rel == "" && common.IsFile(args.Config, npmManifestFile) || module && manifestDir == args.Rel || vitest || resolves {
		pj := rule.NewRule(libraryKind, common.PackageJSONName)
		pj.SetAttr("srcs", []string{npmManifestFile})
		pj.SetAttr("visibility", []string{"//visibility:public"})
		result.Gen = append(result.Gen, pj)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	packaged, err := common.IsPnpmPackage(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	if packaged {
		files, ok := common.WithoutQtTranslations(args, languageName, rep)
		if !ok {
			return language.GenerateResult{}
		}
		packaged = !hasTypeScript(files)
	}
	data, err := common.ImportedDataLibraries(args, javascriptKinds, libraryKind, languageName, rep.Fail)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	for _, library := range data {
		result.Gen = append(result.Gen, library)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if common.RunByDeno(args.Config, args.Rel) {
		rules, denoErr := common.DenoRules(args)
		if denoErr != nil {
			rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, denoErr)
			return language.GenerateResult{}
		}
		for _, r := range rules {
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
		}
		return mergeStale(args, result, nil)
	}
	if len(sources) == 0 {
		if packaged {
			if result, err = common.CompileNpmManifest(args, common.AddNpmPackage(result, packageKind, packageName, nil)); err != nil {
				common.FailManifest(rep, err)
				return language.GenerateResult{}
			}
		}
		return mergeStale(args, result, nil)
	}

	plans := common.ReadJSSources(args, naming, sources, rep)
	for i := range plans {
		plans[i].Refs = placeable(args, plans[i].Src, plans[i].Refs, browser, rep)
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}

	owners := common.FileOwners(args, javascriptKinds)
	plans = slices.DeleteFunc(plans, func(p common.JSSource) bool {
		return owners.Hidden(p.Src, naming.Kind(p), p.Name) || slices.ContainsFunc(owners.Of(p.Src), func(o common.Owner) bool { return o.Ours() && o.Attr == qmlSourcesAttr })
	})
	plans = naming.WithoutOtherTargets(owners, plans)
	naming.FindHolders(args, owners, plans)
	naming.JoinCycles(args, plans, func(p common.JSSource) bool { return !p.Test })
	claimants := make([]Claimant, 0, len(plans)*2)
	for i := range plans {
		p := &plans[i]
		binary := common.BinaryName(p.Name)
		p.Entry = p.Entry && !common.CoveredBinary(left, javascriptKinds, binaryKind, binary, p.Src)
		if !p.Held && !p.Joined {
			claimants = append(claimants, Claimant{Name: p.Name, Source: p.Src, Kind: naming.Kind(*p)})
		}
		if p.Entry {
			holder, covered := common.JSBinaryHolder(left, binaryKind, binary, p.Src, manages(args.File, *p))
			if p.Entry = !covered; covered {
				continue
			}
			claimants = append(claimants, Claimant{Name: binary, Source: path.Join(args.Rel, p.Src), Kind: binaryKind, Holder: holder, Yield: func() { p.Entry = false }})
		}
	}
	if checkErr := common.CheckClaims(left.File, args.OtherGen, common.YieldClaims(left, languageName, claimants)); checkErr != nil {
		rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, checkErr)
		return language.GenerateResult{}
	}

	tests := common.NewJSTests(args, naming)
	var libraries []string
	for _, p := range plans {
		if p.Test {
			if p.Held || tests.HasCustomRunner(p) {
				continue
			}
			r, refs, ruleErr := tests.Rule(p)
			if ruleErr != nil {
				common.FailManifest(rep, ruleErr)
				return language.GenerateResult{}
			}
			if r == nil {
				continue
			}
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(refs))
			continue
		}
		libraries = append(libraries, p.Libraries...)
		if !p.Held && !p.Joined {
			r := rule.NewRule(libraryKind, p.Name)
			r.SetAttr("srcs", p.LibrarySources())
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(p.LibraryRefs()))
		}
		if p.Entry {
			if p.Tie != nil {
				rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, p.Tie)
				return language.GenerateResult{}
			}
			bin := rule.NewRule(binaryKind, common.BinaryName(p.Name))
			bin.SetAttr("main", p.Src)
			bin.SetAttr("data", []string{":" + p.Library})
			result.Gen = append(result.Gen, bin)
			result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
		}
	}
	if packaged {
		if result, err = common.CompileNpmManifest(args, common.AddNpmPackage(result, packageKind, packageName, libraries)); err != nil {
			common.FailManifest(rep, err)
			return language.GenerateResult{}
		}
	}
	common.MarkFixtureTestonly(args, slices.DeleteFunc(slices.Clone(result.Gen), func(r *rule.Rule) bool {
		return r.Kind() == linkKind
	})...)
	return mergeStale(args, result, tests.Left())
}

func hasTypeScript(files []string) bool {
	for _, f := range files {
		if strings.HasSuffix(f, ".d.ts") || strings.HasSuffix(f, ".d.mts") || strings.HasSuffix(f, ".d.cts") {
			continue
		}
		if common.HasExt(f, []string{".ts", ".tsx", ".mts", ".cts"}) {
			return true
		}
	}
	return false
}

func manages(file *rule.File, p common.JSSource) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		data := r.AttrStrings("data")
		return common.RunsMain(file, r, p.Src) && (IsEntryFile(p.Src) || len(data) == 1 && common.IsLibraryLabel(file, libraryKind, p, data[0]))
	}
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult, left map[string]bool) language.GenerateResult {
	common.CarryData(args.File, result.Gen, libraryKind)
	result = common.DropPackageWithoutManifest(args, javascriptKinds, result, packageKind, packageName)
	stale := staleRules(args)
	return common.MergeStaleOwned(args, result, javascriptKinds, func(r *rule.Rule) bool { return !(r.Kind() == testKind && left[r.Name()]) && stale(r) })
}

func staleRules(args language.GenerateArgs) func(*rule.Rule) bool {
	entries, lost := common.NewEntries(args, javascriptKinds), common.LostProgram(args, javascriptKinds)
	return func(r *rule.Rule) bool {
		switch r.Kind() {
		case linkKind:
			return r.Name() == linkName && entries.Gone(npmManifestFile) && entries.Unedited(r)
		case packageKind, common.NpmManifestKind:
			return false
		case libraryKind:
			return naming.LostLibrary(args, r)
		case testKind:
			return naming.LostTest(args, r)
		case binaryKind:
			return lost(r)
		case common.DenoLibraryKind, common.DenoTestKind:
			return !common.HasSourceOnDisk(args, r)
		}
		return true
	}
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterStaleScripts(languageName, common.StaleRules{Kinds: javascriptKinds, Owns: staleRules})
}
