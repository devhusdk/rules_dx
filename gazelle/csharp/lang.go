package csharp

import (
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "csharp"

const LibraryKind = "csharp_library"

var SupportedExts = []string{".cs"}

const unresolvedHint = "add a local library that declares the namespace or a # gazelle:resolve mapping on the full namespace"

const BinaryKind = "csharp_binary"

const TestKind = "csharp_test"

var projects = common.NewProjectFolders(".csproj", SupportedExts, []string{"bin", "obj"})

func TestTargetName(src string) (string, error) {
	return common.SnakeName(strings.ReplaceAll(src, "/", "_"), SupportedExts)
}

func NewLanguage() language.Language {
	return common.NewClassLang(common.ClassLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       BinaryKind,
		Binaries:       &common.BinarySpec{Clashes: strings.EqualFold},
		Friends:        true,
		SharedNames:    true,
		MixedPackages:  true,
		DefsPackage:    "@rules_dx//csharp:defs.bzl",
		UnresolvedHint: unresolvedHint,
		Exts:           SupportedExts,
		TestNames:      common.TestNames{Suffixes: []string{"Test", "Tests"}},
		PackageIDs:     true,
		Parse:          Parse,
		ParsesAhead:    true,
		IsStdLib:       IsStdLib,
		External:       "nuget",
		Candidates:     namespaceCandidates,
		Tests:          &common.TestSpec{Kind: TestKind, Name: TestTargetName},
		Dotnet:         true,
		Mask:           common.MaskCSharpStyle,
		Projects:       projects,
	})
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(projects)
}
