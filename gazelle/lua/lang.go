package lua

import (
	"errors"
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
	cModuleKind: {},
}

type luaLang struct {
	*common.SingleLang
	libraries map[string]string
	rocks     rockModules
}

func NewLanguage() language.Language {
	l := &luaLang{libraries: map[string]string{}}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind, cModuleKind},
		Kinds:          luaKinds,
		DefsPackage:    "lua:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		IsStdLib:       IsStdLib,
		External:       "luarocks",
		RunnerPackages: map[string]string{specRunner: "busted"},
		MissingExternalHint: func(_ *config.Config, _, name string) string {
			if name != specRunner {
				return ""
			}
			return "spec files run through busted; add \"busted\" to test_dependencies in your *.rockspec and run dx update --apply"
		},
		LocalHint:      l.misnamed,
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Generate:       l.generate,
	})
	return l
}

func (l *luaLang) misnamed(_ *config.Config, _, name string) string {
	stem := strings.ReplaceAll(name, ".", "/")
	for _, file := range slices.Sorted(maps.Keys(l.libraries)) {
		if listed, ok := l.rocks.paths[file]; ok && listed != name {
			continue
		}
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
	if module := r.AttrString("module"); r.Kind() == cModuleKind && module != "" {
		return l.Indexed(r, f, []resolve.ImportSpec{{Lang: languageName, Imp: module}})
	}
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

func (l *luaLang) generate(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	rep.Adopt(adoption(args))
	modules, readErr := readRockspecs(args.Config.RepoRoot)
	if readErr != nil {
		rep.Fail(common.InPackage(args.Rel), "lua: %v", readErr)
		return language.GenerateResult{}
	}
	l.rocks = modules
	parsed := map[*rule.Rule]*requires{}
	result := common.GeneratePackage(args, kinds, rep, common.PackagePlan{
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
			library := common.PlanSources(LibraryKind, libName, args.Rel, left, nil)
			library.Parse = track(parsed, library.Rule)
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
			test.Parse = track(parsed, test.Rule)
			written := common.ExistingRule(args.File, TestKind, test.Rule.Name())
			if isSpec(src) {
				if noteErr := noteUnreadSettings(args.Config.RepoRoot, written); noteErr != nil {
					return common.PlannedRule{}, noteErr
				}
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
	for i, r := range result.Gen {
		if names, ok := common.UnwrapImportSet(result.Imports[i]); ok && parsed[r] != nil {
			result.Imports[i] = common.ImportSet{
				Conditional: parsed[r].conditional(names),
				Names:       names,
			}
		}
	}
	return result
}

type requires struct{ required, optional map[string]bool }

func (r *requires) conditional(names []string) map[string]bool {
	conditional := map[string]bool{}
	for _, name := range names {
		conditional[name] = r.optional[name] && !r.required[name]
	}
	return conditional
}

func track(parsed map[*rule.Rule]*requires, r *rule.Rule) func([]byte) []string {
	seen := &requires{required: map[string]bool{}, optional: map[string]bool{}}
	parsed[r] = seen
	return func(content []byte) []string {
		names, optional := parseRequires(content)
		for _, name := range names {
			if optional[name] {
				seen.optional[name] = true
			} else {
				seen.required[name] = true
			}
		}
		return names
	}
}

const bustedSettings = ".busted"

func noteUnreadSettings(repoRoot string, written *rule.Rule) error {
	named := func(label string) bool { return strings.HasSuffix(label, bustedSettings) }
	if written != nil && slices.ContainsFunc(written.AttrStrings("data"), named) {
		return nil
	}
	if _, err := os.Stat(filepath.Join(repoRoot, bustedSettings)); errors.Is(err, fs.ErrNotExist) {
		return nil
	} else if err != nil {
		return err
	}
	common.NoteSkipped(languageName, bustedSettings, errors.New("the generated spec tests do not read it or its helper; "+
		"add exports_files([\".busted\"]) to the root BUILD.bazel and name both files in data of each spec test"))
	return nil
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
