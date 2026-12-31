package common

import (
	"io/fs"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const testDataGroup = "test_data"

type TestDataSpec struct {
	Folders      []string
	IsTest       func(pkg, name string) bool
	IsSource     func(name string) bool
	TestExcludes []string
	Owned        func(c *config.Config, rel string) bool
	NestedOnly   bool
	NoTests      bool
	Group        string
}

func (d TestDataSpec) group() string {
	if d.Group != "" {
		return d.Group
	}
	return testDataGroup
}

var testData []TestDataSpec

func RegisterTestData(d TestDataSpec) { testData = append(testData, d) }

var fixtureFolders []func(c *config.Config, file string) bool

func RegisterFixtureFolders(holds func(c *config.Config, file string) bool) {
	fixtureFolders = append(fixtureFolders, holds)
}

func IsFixtureFile(c *config.Config, file string) bool {
	return slices.ContainsFunc(fixtureFolders, func(holds func(*config.Config, string) bool) bool { return holds(c, file) })
}

func (d TestDataSpec) folder(rel string) (string, bool) {
	dirs := strings.Split(rel, "/")
	for i, dir := range dirs {
		if slices.Contains(d.Folders, dir) {
			return path.Join(dirs[:i+1]...), true
		}
	}
	return "", false
}

type testTree struct{ tests, data bool }

func (d TestDataSpec) read(c *config.Config, root string) testTree {
	return Cached(c, "test data "+d.group()+" "+strings.Join(d.TestExcludes, " "), root, func() testTree {
		var found testTree
		err := WalkDir(c, root, func(name string, entry fs.DirEntry, err error) error {
			switch {
			case err != nil:
				return err
			case entry.IsDir() && name != root && (Excluded(c, name) || strings.HasPrefix(entry.Name(), ".")):
				return fs.SkipDir
			case entry.IsDir() || Excluded(c, name):
				return nil
			}
			switch {
			case d.IsTest(path.Dir(name), entry.Name()):
				found.tests = true
			case d.isData(c, name):
				found.data = true
			}
			return nil
		})
		if err != nil {
			return testTree{}
		}
		return found
	})
}

func (d TestDataSpec) isData(c *config.Config, name string) bool {
	base := path.Base(name)
	return !strings.HasPrefix(base, ".") && !d.IsSource(base) && !slices.Contains(c.ValidBuildFileNames, base)
}

func (d TestDataSpec) root(c *config.Config, rel string) (string, bool) {
	root, ok := d.folder(rel)
	if !ok || d.Owned != nil && d.Owned(c, root) {
		return "", false
	}
	found := d.read(c, root)
	return root, found.data && (d.NoTests || found.tests)
}

func TestDataLabel(c *config.Config, d TestDataSpec, rel string) (string, bool) {
	root, ok := d.root(c, rel)
	if !ok {
		return "", false
	}
	return label.New("", root, testDataGroup).String(), true
}

func IsTestDataLabel(entry string) bool { return strings.HasSuffix(entry, ":"+testDataGroup) }

func (d TestDataSpec) Nested(c *config.Config, root string) []string {
	return nestedGroups(c, root, d.group(), finishedTestData(c, d.group()))
}

func finishedTestData(c *config.Config, group string) map[string]bool {
	return Cached(c, "test data groups", group, func() map[string]bool { return make(map[string]bool) })
}

func generatedTestData(r *rule.Rule, excludes []string) bool {
	return r.Attr("srcs") != nil && strings.Contains(build.FormatString(r.Attr("srcs")), `"`+excludes[0]+`"`)
}

func FinishTestData(args language.GenerateArgs, rules []*rule.Rule) language.GenerateResult {
	c := args.Config
	for _, d := range testData {
		folder, inside := d.folder(args.Rel)
		if !inside {
			continue
		}
		group := d.group()
		old := ExistingRule(args.File, resourceGroupKind, group)
		taken := slices.ContainsFunc(rules, func(r *rule.Rule) bool { return r.Name() == group && r.Kind() != resourceGroupKind })
		root, wanted := d.root(c, args.Rel)
		if root != args.Rel || d.NestedOnly {
			wanted = wanted && (args.File != nil || len(rules) > 0) &&
				holdsFile(c, args.Rel, func(dir string) bool { return !IsPackage(c, dir) },
					func(name string) bool {
						if d.NestedOnly {
							return d.isData(c, name)
						}
						return !slices.Contains(c.ValidBuildFileNames, path.Base(name)) && !d.IsTest(path.Dir(name), path.Base(name))
					})
		}
		wanted = wanted && !taken
		finishedTestData(c, group)[args.Rel] = wanted
		if !wanted {
			if taken || old == nil || old.ShouldKeep() || !generatedTestData(old, d.TestExcludes) {
				continue
			}
			old.DelAttr("srcs")
			return language.GenerateResult{Empty: []*rule.Rule{rule.NewRule(resourceGroupKind, group)}}
		}
		var groups []string
		if args.Rel == folder {
			groups = d.Nested(c, folder)
		}
		want := resourceEntries(AllFilesGlob(args, d.TestExcludes...), group, groups)
		r := rule.NewRule(resourceGroupKind, group)
		if old == nil || old.Attr("srcs") == nil {
			r.SetAttr("srcs", want)
			r.SetAttr("visibility", []string{"//visibility:public"})
		} else {
			written := old.Attr("srcs")
			r.SetAttr("srcs", replacingAttr{written})
			if merged := resourceEntries(written, group, groups); !KeptAttr(old, "srcs") && !SameExpr(merged, written) {
				r.SetAttr("srcs", replacingAttr{merged})
				old.SetAttr("srcs", merged)
			}
		}
		return language.GenerateResult{Gen: []*rule.Rule{r}, Imports: []any{nil}}
	}
	return language.GenerateResult{}
}
