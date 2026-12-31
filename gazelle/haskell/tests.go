package haskell

import (
	"maps"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

func testSources(args language.GenerateArgs) func(file string) bool {
	pkg := nearestPackage(args.Config, args.Rel)
	return func(file string) bool {
		return isSupported(file) && (IsTestSource(file) || pkg.testMain(path.Join(args.Rel, file)))
	}
}

func declaresMain(args language.GenerateArgs, file string, rep common.Reporter) bool {
	content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
	return ok && Parse(content).Main
}

const (
	mainFileAttr   = "main_file"
	specSuffix     = "Spec"
	toolsAttr      = "tools"
	discoverTool   = "hspec-discover-exe-hspec-discover"
	discoverModule = "Test.Hspec.Discover"
)

var discoverRe = regexp.MustCompile(`\{-#\s*OPTIONS_GHC\b[^#]*-pgmF\s*=?\s*hspec-discover\b`)

func discoverTools() []string {
	return []string{"@" + common.HubName(ecosystem) + "//:" + discoverTool}
}

func namesASource(_ language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
	main, text := value.(*build.StringExpr)
	return text && slices.Contains(r.AttrStrings("srcs"), main.Value)
}

func isDiscoverTool(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
	return common.SameExpr(value, rule.ExprFromValue(discoverTools()))
}

func discoverDrivers(args language.GenerateArgs, compiled, tests func(file string) bool, rep common.Reporter) map[string][]string {
	drivers := make(map[string][]string)
	for _, file := range args.RegularFiles {
		if !compiled(file) || !tests(file) {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
		if ok && discoverRe.Match(content) {
			drivers[file] = discoveredSpecs(file, args.RegularFiles)
		}
	}
	return drivers
}

func discoveredSpecs(driver string, files []string) []string {
	var specs []string
	for _, file := range files {
		below := file
		if dir := path.Dir(driver); dir != "." {
			var inside bool
			if below, inside = strings.CutPrefix(file, dir+"/"); !inside {
				continue
			}
		}
		if file != driver && isSupported(file) && isSpecModule(below) {
			specs = append(specs, file)
		}
	}
	return specs
}

func isSpecModule(file string) bool {
	parts := strings.Split(strings.TrimSuffix(file, path.Ext(file)), "/")
	if name := parts[len(parts)-1]; name == specSuffix || !strings.HasSuffix(name, specSuffix) {
		return false
	}
	return !slices.ContainsFunc(parts, func(part string) bool {
		first, _ := utf8.DecodeRuneInString(part)
		return !unicode.IsUpper(first) || !moduleFile.MatchString(part)
	})
}

func discovered(drivers map[string][]string) map[string]bool {
	found := make(map[string]bool)
	for specs := range maps.Values(drivers) {
		for _, spec := range specs {
			found[spec] = true
		}
	}
	return found
}

func noticeUnrunTests(args language.GenerateArgs, owners *common.Owners, shared map[string]bool, drivers map[string][]string, tests, compiled func(file string) bool, rep common.Reporter) {
	run := discovered(drivers)
	for _, file := range args.RegularFiles {
		if _, driver := drivers[file]; driver || run[file] {
			continue
		}
		if compiled(file) && tests(file) && !shared[file] && len(owners.Of(file)) == 0 && !declaresMain(args, file, rep) {
			common.NoticeSkippedFile(path.Join(args.Rel, file), "declares no main, so no haskell_test runs it: import it from a test program")
		}
	}
}

func testSpec(args language.GenerateArgs, shared map[string]bool, drivers map[string][]string, compiled, tests func(file string) bool, rep common.Reporter) *common.TestSpec {
	return &common.TestSpec{
		Kind:     TestKind,
		IsSource: func(file string) bool { return compiled(file) && tests(file) && !shared[file] },
		HoldsTests: func(file string) bool {
			_, driver := drivers[file]
			return driver || declaresMain(args, file, rep)
		},
		Name: TestTargetName,
		Primary: func(r *rule.Rule) string {
			main := r.AttrString(mainFileAttr)
			if _, driver := drivers[main]; driver || main != "" && common.CheckRegular(filepath.Join(args.Dir, filepath.FromSlash(main))) != nil {
				return main
			}
			return ""
		},
		Imports: func(src string, parsed common.ParsedSource) []string {
			specs, driver := drivers[src]
			if !driver {
				return parsed.Imports
			}
			names := []string{discoverModule}
			own := map[string]bool{}
			for _, spec := range specs {
				if content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, spec); ok {
					found := Parse(content)
					own[common.MustAs[string](found.Facts)] = true
					names = common.UnionStrings(names, found.Imports)
				}
			}
			return slices.DeleteFunc(names, func(name string) bool { return own[name] })
		},
		Make: func(name, src string, _ []byte, parsed common.ParsedSource) (*rule.Rule, error) {
			r := rule.NewRule(TestKind, name)
			r.SetAttr("srcs", []string{src})
			if specs, driver := drivers[src]; driver {
				r.SetAttr("srcs", common.UnionStrings([]string{src}, specs))
				r.SetAttr(mainFileAttr, src)
				r.SetAttr(toolsAttr, discoverTools())
			}
			setMainFunction(r, common.ExistingRule(args.File, TestKind, name), common.MustAs[string](parsed.Facts))
			return r, nil
		},
	}
}
