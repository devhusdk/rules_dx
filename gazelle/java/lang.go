package java

import (
	"maps"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const languageName = "java"

const LibraryKind = common.JavaLibraryKind

const TestKind = "java_test"

const BinaryKind = "java_binary"

var SupportedExts = []string{".java"}

var testNames = common.TestNames{Prefix: "Test", Suffixes: []string{"Test", "Tests", "TestCase"}}

var sourceRoots = common.NewJVMSourceRoots(languageName, SupportedExts, testNames, Parse, nil).WithModules("module-info.java").WithSourceSets(projectSets)

const androidResourcesKind = "android_resources"

type javaLang struct{ *common.SingleLang }

func (l *javaLang) Kinds() map[string]rule.KindInfo {
	kinds := maps.Clone(l.SingleLang.Kinds())
	kinds[androidResourcesKind] = rule.KindInfo{}
	return kinds
}

func (l *javaLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != androidResourcesKind {
		return l.SingleLang.Imports(c, r, f)
	}
	pkg := r.AttrString("custom_package")
	if pkg == "" {
		return nil
	}
	return []resolve.ImportSpec{{Lang: languageName, Imp: pkg + ".R"}}
}

func (l *javaLang) FinishPackage(args language.GenerateArgs) (language.GenerateResult, []common.GenerationError) {
	return l.Finish(args, finishJava)
}

func finishJava(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	result := common.FinishResourceLibrary(args, kinds, rep)
	plugins := common.FinishProcessorPaths(args)
	result.Gen = append(result.Gen, plugins.Gen...)
	result.Imports = append(result.Imports, plugins.Imports...)
	result.Empty = append(result.Empty, plugins.Empty...)
	return result
}

func NewLanguage() language.Language { return &javaLang{newSingleLang()} }

func newSingleLang() *common.SingleLang {
	return common.NewClassLang(common.ClassLangSpec{
		Projects:       sourceRoots,
		MavenLayout:    true,
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       BinaryKind,
		DefsPackage:    "java:defs.bzl",
		UnresolvedHint: "add a local library, a Maven artifact with dx add maven:<group>:<artifact> <version>, or a # gazelle:resolve mapping on the qualified import or its package",
		Exts:           SupportedExts,
		TestNames:      testNames,
		SourceSets:     common.KotlinSourceSets(),
		ClassIDs:       true,
		PackageIDs:     true,
		Parse:          Parse,
		ParsesAhead:    true,
		IsStdLib:       IsStdLib,
		Candidates:     common.JVMCandidates,
		Peers:          []string{"kotlin", "scala", "twirl"},
		Android:        true,
		External:       "maven",
		Resources:      true,
		Processors:     true,
		PluginKind:     common.JavaPluginKind,
		Tests: &common.TestSpec{
			PackageNames: []string{"package-info"},
			Kind:         TestKind,
			Name:         TestTargetName,
			IsImplicit:   IsTestImplicit,
		},
		TestClass: true,
		BenchKind: "java_bench",
		Binary:    true,
	})
}

func TestTargetName(src string) (string, error) {
	return common.SnakeName(strings.ReplaceAll(src, "/", "_"), SupportedExts)
}

func IsTestImplicit(imp string) bool {
	if strings.HasPrefix(imp, "org.junit.jupiter.") || strings.HasPrefix(imp, "org.junit.platform.") {
		return false
	}
	return imp == "org.junit" || strings.HasPrefix(imp, "org.junit.")
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterFileLibrary(LibraryKind, common.ResourceFiles)
	common.RegisterProjectFolders(sourceRoots)
}
