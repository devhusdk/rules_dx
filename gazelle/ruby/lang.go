package ruby

import (
	"path"
	"slices"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const languageName = "ruby"

var rubyKinds = map[string]rule.KindInfo{
	LibraryKind: kindInfo(),
	BinaryKind:  kindInfo(),
	TestKind:    kindInfo(dataAttr),
}

type rubyLang struct{ *common.SingleLang }

func NewLanguage() language.Language {
	return &rubyLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          rubyKinds,
		ExtraKinds:     []string{BinaryKind, TestKind},
		DefsPackage:    "ruby:defs.bzl",
		ImportAttr:     "srcs",
		Identity:       ClassIdentity,
		IsImportSource: isSupported,
		IsStdLib:       IsStdLib,
		External:       "ruby",
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})}
}

func (l *rubyLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !isSupported(src) || isProjectFile(src) || IsTestSource(pkg, src) {
			continue
		}
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: LoadPath(pkg, src)},
			resolve.ImportSpec{Lang: languageName, Imp: RelativeKey(pkg, src)})
	}
	return l.Indexed(r, f, specs)
}

func (l *rubyLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	l.SingleLang.Resolve(c, ix, rc, r, raw, from)
	resolveData(c, ix, r, from)
}

func markTestSupport(args language.GenerateArgs, rules []*rule.Rule) {
	for _, r := range rules {
		srcs := r.AttrStrings("srcs")
		outside := func(src string) bool { return !inTestFolder(path.Dir(path.Join(args.Rel, src))) }
		if r.Kind() == TestKind || len(srcs) == 0 || slices.ContainsFunc(srcs, outside) {
			continue
		}
		if common.ExistingRule(args.File, r.Kind(), r.Name()) == nil {
			r.SetAttr("testonly", true)
		}
	}
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) || isProjectFile(name) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if isRailsRoot(args.Config, args.Rel) {
		return generateRails(args, rep)
	}
	args, _, ok := sourceRoots.Join(args, kinds, languageName, rep)
	if !ok {
		return language.GenerateResult{}
	}
	requireTestFolders(args, rep)
	required := requiredInPackage(args, rep)
	scripts := packageScripts(args, rep)
	var data []string
	if group, found := common.TestDataLabel(args.Config, testData, args.Rel); found {
		data = []string{group}
	}
	runners := make(map[string]string)
	preloads := make(map[string][]string)
	result := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     func(name string) bool { return scripts[name] || isSupported(name) && !IsTestSource(args.Rel, name) },
		DirName:      DirTargetName,
		MainRule:     BinaryKind,
		Binaries: &common.BinarySpec{
			DepsFollowImports: true,
			Shared: func(src string, _ common.ParsedSource) bool {
				return required(RelativeKey(args.Rel, src)) || required(LoadPath(args.Rel, src))
			},
			Make: func(r *rule.Rule, existing common.ExistingBinary, src string, _ []byte, _ common.ParsedSource) error {
				if existing.Rule == nil {
					r.SetAttr("main", src)
					if scripts[src] {
						r.SetName(common.BinaryName(r.Name()))
					}
				}
				return nil
			},
		},
		Parse: func(c []byte) common.ParsedSource { return Parse(c, args.Rel) },
		ParseAt: func(name string, c []byte) common.ParsedSource {
			dir := path.Join(args.Rel, path.Dir(name))
			parsed := parseIn(c, args.Rel, dir)
			globbed, err := referencedImports(args.Config.RepoRoot, args.Rel, dir, c)
			if err != nil {
				rep.Fail(common.InPackage(args.Rel), "%s: %v", name, err)
			}
			parsed.Imports = append(parsed.Imports, globbed...)
			slices.Sort(parsed.Imports)
			parsed.Imports = slices.Compact(parsed.Imports)
			parsed.Main = scripts[name] || parsed.Main && !isProjectFile(name)
			return parsed
		},
		Siblings: func(c []byte) map[string]string { return requiredSiblings(c, args.Rel) },
		IsStdLib: IsStdLib,
		Wrap:     common.WrapImportSet,
		Tests: &common.TestSpec{
			Kind:     TestKind,
			IsSource: func(name string) bool { return isSupported(name) && IsTestSource(args.Rel, name) },
			Name:     func(src string) (string, error) { return common.SnakeName(src, SupportedExts) },
			Make: func(name, src string, _ []byte, parsed common.ParsedSource) (*rule.Rule, error) {
				r := rule.NewRule(TestKind, name)
				r.SetAttr("srcs", []string{src})
				if isSpec(src) {
					runners[name] = setSpecMain(args.Config, r, src, parsed.Imports, writtenMain(args.File, name))
					if runners[name] != "" && r.Attr("args") != nil {
						setup, err := rspecRequired(args.Config.RepoRoot, args.Rel)
						if err != nil {
							return nil, err
						}
						r.SetAttr("args", append(r.AttrStrings("args"), setup.args...))
						preloads[name] = setup.imports
					}
				}
				common.NewEntries(args, kinds).Set(r, "data", data, func(entry string, _ common.EntryKind) bool { return common.IsTestDataLabel(entry) })
				return r, nil
			},
		},
	}, rep)
	markTestSupport(args, result.Gen)
	for _, r := range result.Gen {
		planData(args, kinds, r, rep)
	}
	for i, r := range result.Gen {
		if runner := runners[r.Name()]; runner != "" {
			set := common.MustAs[common.ImportSet](result.Imports[i])
			for _, name := range append([]string{runner}, preloads[r.Name()]...) {
				if !slices.Contains(set.Names, name) {
					set.Names = append(set.Names, name)
				}
			}
			result.Imports[i] = set
		}
	}
	return result
}

func requiredInPackage(args language.GenerateArgs, rep common.Reporter) func(id string) bool {
	required := sync.OnceValue(func() []string {
		var ids []string
		for _, file := range common.TestFiles(args, TestKind, args.RegularFiles, isSupported) {
			dir := path.Join(args.Rel, path.Dir(file))
			ids = append(ids, common.ReadImports(args, languageName, []string{file}, func(content []byte) []string { return requiredFiles(content, dir) }, rep)...)
		}
		return ids
	})
	return func(id string) bool { return slices.Contains(required(), id) }
}

var selfRunners = []string{"minitest/autorun", "rspec/autorun", "test/unit"}

func writtenMain(file *rule.File, name string) build.Expr {
	if file == nil {
		return nil
	}
	for _, r := range file.Rules {
		if r.Kind() == TestKind && r.Name() == name {
			return r.Attr("main")
		}
	}
	return nil
}

func setSpecMain(c *config.Config, r *rule.Rule, src string, imports []string, written build.Expr) string {
	if slices.ContainsFunc(imports, func(name string) bool { return slices.Contains(selfRunners, name) }) {
		r.SetAttr("main", src)
		return ""
	}
	for _, name := range []string{"rspec", "rspec/core"} {
		if repo := gemRepo(c, name); repo != "" {
			main := "@" + repo + "//bin:rspec"
			if written != nil && !common.SameExpr(written, rule.ExprFromValue(main)) {
				return ""
			}
			r.SetAttr("main", main)
			r.SetAttr("args", []string{"$(rootpath " + src + ")"})
			return name
		}
	}
	if written != nil {
		return ""
	}
	return "rspec"
}

func gemRepo(c *config.Config, name string) string {
	if common.MappedByOverride(c, languageName, name) {
		mapped, _ := common.FindRuleWithOverride(c, resolve.ImportSpec{Lang: languageName, Imp: name}, languageName)
		return mapped.Repo
	}
	labels, _ := common.ExternalLabels(c, languageName, name)
	if len(labels) == 0 {
		return ""
	}
	return labels[0].Repo
}

var testData = common.TestDataSpec{
	Folders:      []string{"test", "spec"},
	IsTest:       func(pkg, name string) bool { return isSupported(name) && IsTestSource(pkg, name) },
	IsSource:     isSupported,
	TestExcludes: []string{"**/*_test.rb", "**/*_spec.rb"},
	Owned: func(c *config.Config, rel string) bool {
		_, owned := railsOwner(c, rel)
		return owned
	},
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterTestData(testData)
	common.RegisterProjectFolders(sourceRoots)
	common.RegisterFolderOwner(railsOwner)
}
