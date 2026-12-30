package perl

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	supportSuffix = "_test_support"
	includesAttr  = "includes"
	localPrefix   = ":"
)

type testSupport struct {
	name                          string
	helpers, data, tests, modules []string
}

func findTestSupport(args language.GenerateArgs, tree common.SourceTree, kinds map[string]rule.KindInfo, srcs, tests []string, rep common.Reporter) (testSupport, error) {
	if len(tests) == 0 {
		return testSupport{}, nil
	}
	libName, err := common.PackageLibraryName(args, languageName, kinds)
	if err != nil {
		return testSupport{}, err
	}
	s := testSupport{name: libName + supportSuffix, tests: tests}
	for _, src := range srcs {
		s.modules = append(s.modules, ModuleName(args.Rel, src))
	}
	helpers, err := tree.Tree(testDir, isSupported)
	if err != nil {
		return testSupport{}, err
	}
	s.helpers = common.FileOwners(args, kinds).Left(common.Placeable(args, kinds, helpers), LibraryKind, s.name)
	slices.Sort(s.helpers)
	keep, err := dataFilter(args, rep)
	if err != nil {
		return testSupport{}, err
	}
	hidden := tree
	hidden.Hidden = true
	files, err := hidden.Tree(testDir, func(name string) bool { return path.Ext(name) != testExt && keep(name) })
	if err != nil {
		return testSupport{}, err
	}
	s.data = append(unlistedData(args, s.name, files), testData.Nested(args.Config, path.Join(args.Rel, testDir))...)
	return s, nil
}

func (s testSupport) empty() bool { return len(s.helpers)+len(s.data) == 0 }

func (s testSupport) library(args language.GenerateArgs) []common.PlannedRule {
	if s.empty() {
		return nil
	}
	lib := common.PlanSources(LibraryKind, s.name, args.Rel, s.helpers, s.parseOutside)
	if len(s.helpers) == 0 {
		lib.Rule.DelAttr("srcs")
	}
	if common.ExistingRule(args.File, LibraryKind, s.name) == nil {
		lib.Rule.SetAttr("testonly", true)
	}
	setLibraryData(args, lib.Rule, s.data)
	common.NewEntries(args, perlKinds).Set(lib.Rule, includesAttr, s.includes(), func(entry string, _ common.EntryKind) bool {
		return entry == "." || entry == testDir || strings.HasPrefix(entry, testDir+"/")
	})
	return []common.PlannedRule{lib}
}

func (s testSupport) includes() []string {
	if len(s.helpers) == 0 {
		return nil
	}
	dirs := []string{"."}
	for _, helper := range s.helpers {
		dirs = append(dirs, helperRoot(helper))
	}
	slices.Sort(dirs)
	return slices.Compact(dirs)
}

func helperRoot(helper string) string {
	for dir := path.Dir(helper); dir != "."; dir = path.Dir(dir) {
		if path.Base(dir) == libDir {
			return dir
		}
	}
	return testDir
}

func (s testSupport) parseTest(content []byte) []string {
	names := s.parseOutside(content)
	if !s.empty() {
		names = append(names, localPrefix+s.name)
	}
	return names
}

func (s testSupport) parseOutside(content []byte) []string {
	return slices.DeleteFunc(ParseImports(content), func(name string) bool {
		return !slices.Contains(s.modules, name) && slices.ContainsFunc(s.helpers, func(helper string) bool { return s.loads(name, helper) })
	})
}

func (s testSupport) loads(name, helper string) bool {
	root, found := strings.CutSuffix("./"+helper, "/"+strings.ReplaceAll(name, "::", "/")+SupportedExts[0])
	if !found {
		return false
	}
	root = path.Clean(root)
	return root == "." || root == testDir || root == helperRoot(helper) ||
		slices.ContainsFunc(s.tests, func(test string) bool { return path.Dir(test) == root })
}
