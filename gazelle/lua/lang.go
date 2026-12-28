package lua

import (
	"fmt"
	"maps"
	"path"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const languageName = "lua"

var luaKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	TestKind: {
		MatchAttrs:    []string{"main"},
		NonEmptyAttrs: map[string]bool{"main": true, "srcs": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"main": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
}

type luaLang struct {
	*common.SingleLang
	libraries map[string]string
}

func NewLanguage() language.Language {
	l := &luaLang{libraries: map[string]string{}}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          luaKinds,
		DefsPackage:    "lua:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		IsStdLib:       IsStdLib,
		External:       "luarocks",
		MissingExternalHint: func(_ *config.Config, _, name string) string {
			if name != specRunner {
				return ""
			}
			return "spec files run through busted; add \"busted\" to test_dependencies in your *.rockspec and run dx update --apply"
		},
		LocalHint:      l.misnamed,
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})
	return l
}

func (l *luaLang) misnamed(name string) string {
	stem := strings.ReplaceAll(name, ".", "/")
	for _, file := range slices.Sorted(maps.Keys(l.libraries)) {
		if root := rootBefore(file, name); root != "" {
			return fmt.Sprintf("%s has %s; set strip_import_prefix = \"/%s\" on it", l.libraries[file], file, root)
		}
		if file == stem+sourceExt {
			return fmt.Sprintf("%s has %s under another module name; check its strip_import_prefix and import_prefix", l.libraries[file], file)
		}
	}
	return ""
}

func (l *luaLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
		l.libraries[path.Join(pkg, src)] = "//" + pkg + ":" + r.Name()
		if name, ok := ModuleName(pkg, src, r.AttrString("strip_import_prefix"), r.AttrString("import_prefix")); ok {
			specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: name})
		}
	}
	return l.Indexed(r, f, specs)
}

const (
	benchKind = "lua_bench"
	fuzzKind  = "lua_fuzz_test"
)

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func mainOf(f *rule.File, r *rule.Rule, files []string) string {
	if main := r.AttrString("main"); main != "" {
		name, _ := common.LocalSource(f.Pkg, main)
		return name
	}
	srcs := common.LocalSources(f, r, "srcs")
	named := path.Base(r.Name()) + sourceExt
	if len(srcs) != 1 || slices.Contains(files, named) {
		return named
	}
	return srcs[0]
}

func isBinary(kind string) bool { return kind == BinaryKind || kind == benchKind || kind == fuzzKind }

func claimedByProgram(owners *common.Owners, f *rule.File, files []string) map[string]bool {
	claimed := owners.Where(func(o common.Owner) bool { return o.Ours() && isBinary(o.Kind) })
	if f == nil {
		return claimed
	}
	for _, r := range f.Rules {
		if (isBinary(r.Kind()) || r.Kind() == TestKind) && r.Attr("main") == nil {
			claimed[mainOf(f, r, files)] = true
		}
	}
	return claimed
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	rep.Adopt(adoption(args))
	modules, readErr := readRockspecs(args.Config.RepoRoot)
	if readErr != nil {
		rep.Fail(common.InPackage(args.Rel), "lua: %v", readErr)
		return language.GenerateResult{}
	}
	return common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language: languageName,
		Sources: func() ([]string, []string, error) {
			srcs, tests := packageSources(args, common.FileOwners(args, kinds))
			return srcs, tests, nil
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			left := common.FileOwners(args, kinds).Left(srcs, LibraryKind, libName)
			if len(left) == 0 {
				return nil
			}
			library := common.PlanSources(LibraryKind, libName, args.Rel, left, ParseImports)
			if root := modules.sharedRoot(args.Rel, left); root != "" {
				library.Rule.SetAttr("strip_import_prefix", "/"+root)
			}
			return []common.PlannedRule{library}
		},
		Test: func(src string) (common.PlannedRule, error) {
			test, err := common.PlanTest(TestKind, src, TestTargetName, ParseImports)
			if err != nil {
				return common.PlannedRule{}, err
			}
			written := common.ExistingRule(args.File, TestKind, test.Rule.Name())
			if isSpec(src) {
				return specTest(test, written), nil
			}
			test.Rule.SetAttr("main", src)
			if written != nil {
				for _, attr := range []string{"main", "srcs"} {
					if written.Attr(attr) == nil {
						test.Rule.DelAttr(attr)
					}
				}
			}
			return test, nil
		},
	})
}

func specTest(test common.PlannedRule, written *rule.Rule) common.PlannedRule {
	if written != nil && written.Attr("main") != nil {
		test.Rule.SetAttr("main", written.Attr("main"))
		return test
	}
	parse := test.Parse
	test.Parse = func(content []byte) []string {
		names := parse(content)
		if !slices.Contains(names, specRunner) {
			names = append(names, specRunner)
		}
		sort.Strings(names)
		return names
	}
	return test
}

func packageSources(args language.GenerateArgs, owners *common.Owners) (srcs, tests []string) {
	binary := claimedByProgram(owners, args.File, args.RegularFiles)
	for _, name := range args.RegularFiles {
		switch {
		case !isSupported(name):
		case IsTestSource(name):
			tests = append(tests, name)
		case binary[name]:
		default:
			if _, ok := ModuleName(args.Rel, name, "", ""); ok {
				srcs = append(srcs, name)
			}
		}
	}
	sort.Strings(srcs)
	sort.Strings(tests)
	return srcs, tests
}

func init() { common.RegisterLanguage(NewLanguage) }
