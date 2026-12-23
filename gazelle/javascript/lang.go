package javascript

import (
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
	languageName    = "javascript"
	libraryKind     = "javascript_library"
	testKind        = "javascript_test"
	binaryKind      = "javascript_binary"
	linkKind        = "npm_link_all_packages"
	packageKind     = "npm_package"
	packageJSONName = "package_json"
	packageName     = "pkg"
)

var linkDefs = "@" + common.HubName("npm") + "//:defs.bzl"

var javascriptKinds = map[string]rule.KindInfo{
	libraryKind: common.LibraryKindInfo(),
	testKind:    testKindInfo(),
	binaryKind:  binaryKindInfo(),
	linkKind:    {},
	packageKind: {
		NonEmptyAttrs:  map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{"srcs": true},
	},
}

func testKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"srcs"},
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"srcs":         true,
			"data":         true,
			"node_modules": true,
		},
		ResolveAttrs: map[string]bool{"data": true},
	}
}

func binaryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"main"},
		NonEmptyAttrs:  map[string]bool{"data": true},
		MergeableAttrs: map[string]bool{"data": true, "main": true},
		ResolveAttrs:   map[string]bool{"data": true},
	}
}

func NewLanguage() language.Language { return newLang() }

func newLang() *common.SingleLang {
	return common.NewSingleLang(common.SingleLangSpec{
		LanguageName: languageName,
		LibraryKind:  libraryKind,
		ExtraKinds:   []string{testKind, binaryKind, linkKind, packageKind},
		KindDefs: map[string]string{
			linkKind:    linkDefs,
			packageKind: "@aspect_rules_js//npm:defs.bzl",
		},
		Kinds:       javascriptKinds,
		DefsPackage: "javascript:defs.bzl",
		ImportAttr:  "srcs",
		IsImportSource: func(src string) bool {
			return common.HasExt(src, SupportedExts) || common.IsAssetSource(src)
		},
		Identity: func(src string) string {
			if common.HasExt(src, SupportedExts) {
				return ModuleName(src)
			}
			return src
		},
		PathIdentity:        true,
		IsStdLib:            common.IsNodeBuiltin,
		Find:                common.JSFind(languageName),
		ConfigureExt:        configureExt,
		MissingExternalHint: common.NpmMissingHint,
		UnresolvedHint:      "add a local one-source library or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path, with the module extension removed, or <path>/index)",
		External:            "npm",
		Generate:            generateRules,
	})
}

const npmHubKey = "javascript:npm_hub"

func configureExt(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	common.ConfigureTSPathsExt(c, rel, f, rep)
	if !common.IsFile(c, path.Join(rel, npmLockFile)) {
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

func generateRules(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	var sources []string
	for _, name := range args.RegularFiles {
		if common.HasExt(name, SupportedExts) {
			sources = append(sources, name)
		}
	}
	sort.Strings(sources)
	var result language.GenerateResult
	member, err := common.IsPnpmWorkspaceMember(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, languageName, err)
		return language.GenerateResult{}
	}
	if common.IsFile(args.Config, path.Join(args.Rel, npmLockFile)) || member {
		link := rule.NewRule(linkKind, "node_modules")
		result.Gen = append(result.Gen, link)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if args.Rel == "" && common.IsFile(args.Config, npmManifestFile) {
		pj := rule.NewRule(libraryKind, packageJSONName)
		pj.SetAttr("srcs", []string{npmManifestFile})
		pj.SetAttr("visibility", []string{"//visibility:public"})
		result.Gen = append(result.Gen, pj)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if member {
		files, ok := common.WithoutQtTranslations(args, languageName, rep)
		if !ok {
			return language.GenerateResult{}
		}
		member = !hasTypeScript(files)
	}
	if len(sources) == 0 {
		if member {
			result = addPackage(result, nil)
		}
		return mergeStale(args, result)
	}

	type plan struct {
		name  string
		src   string
		test  bool
		entry bool
		refs  []common.ImportRef
	}
	var plans []plan
	for _, src := range sources {
		content, readErr := common.ReadSource(filepath.Join(args.Dir, src))
		if readErr != nil {
			rep.Fail(common.InPackage(args.Rel), "javascript: %s: read %s: %v", args.Rel, src, readErr)
			continue
		}
		name, readErr := TargetName(src)
		if readErr != nil {
			rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, readErr)
			continue
		}
		p := plan{name: name, src: src, test: IsTestFile(src)}
		p.entry = !p.test && IsEntryFile(src)
		p.refs = common.JSImportRefs(common.ParseSourceImportRefs(src, content, path.Join(args.Rel, path.Dir(src))))
		plans = append(plans, p)
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}

	claimants := make([]Claimant, 0, len(plans)*2)
	for _, p := range plans {
		kind := libraryKind
		if p.test {
			kind = testKind
		}
		claimants = append(claimants, Claimant{Name: p.name, Source: p.src, Kind: kind})
		if p.entry {
			claimants = append(claimants, Claimant{Name: common.BinaryName(p.name), Source: p.src, Kind: binaryKind})
		}
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, claimants); checkErr != nil {
		rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, checkErr)
		return language.GenerateResult{}
	}

	plain := common.CustomRunnerTests(args.File, args.OtherGen, testKind, "jest")
	var jest *common.JestSetup
	var libraries []string
	for _, p := range plans {
		if p.test {
			if plain[p.name] {
				continue
			}
			if jest == nil {
				if jest, err = common.NewJestSetup(args.Config, args.Rel); err != nil {
					rep.Fail(common.InPackage(args.Rel), "javascript: %s: %s generates a jest test; %v", args.Rel, p.src, err)
					return language.GenerateResult{}
				}
			}
			r := rule.NewRule(testKind, p.name)
			r.SetAttr("srcs", []string{p.src})
			jest.Apply(r)
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(p.refs))
			continue
		}
		r := rule.NewRule(libraryKind, p.name)
		r.SetAttr("srcs", []string{p.src})
		libraries = append(libraries, ":"+p.name)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(p.refs))
		if p.entry && !common.CoveredBinary(args.File, binaryKind, common.BinaryName(p.name), servesEntry(p.src)) && !common.HasOwnMain(args, javascriptKinds, common.ExistingRule(args.File, binaryKind, common.BinaryName(p.name)), IsEntryFile) {
			bin := rule.NewRule(binaryKind, common.BinaryName(p.name))
			bin.SetAttr("main", p.src)
			bin.SetAttr("data", []string{":" + p.name})
			result.Gen = append(result.Gen, bin)
			result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
		}
	}
	if member {
		result = addPackage(result, libraries)
	}
	common.MarkFixtureTestonly(args, slices.DeleteFunc(slices.Clone(result.Gen), func(r *rule.Rule) bool {
		return r.Kind() == linkKind
	})...)
	return mergeStale(args, result)
}

func addPackage(result language.GenerateResult, libraries []string) language.GenerateResult {
	pkg := rule.NewRule(packageKind, packageName)
	pkg.SetAttr("srcs", append([]string{npmManifestFile}, libraries...))
	pkg.SetAttr("visibility", []string{"//visibility:public"})
	result.Gen = append(result.Gen, pkg)
	result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	return result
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

func servesEntry(entry string) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool { return r.AttrString("main") == entry }
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	result = common.DropPackageWithoutManifest(args, javascriptKinds, result, packageKind, packageName)
	return common.MergeStaleOwned(args, result, javascriptKinds, func(r *rule.Rule) bool {
		switch r.Kind() {
		case linkKind, packageKind:
			return false
		case testKind:
			return r.AttrString("runner") == ""
		case binaryKind:
			return common.GeneratedBinary(r, "data") && !common.HasOwnMain(args, javascriptKinds, r, IsEntryFile)
		}
		return true
	})
}

func init() { common.RegisterLanguage(NewLanguage) }
