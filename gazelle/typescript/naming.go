package typescript

import (
	"path"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".ts", ".tsx", ".mts", ".cts"}

var DeclarationExts = []string{".d.ts", ".d.mts", ".d.cts"}

var TestSourceSuffixes = []string{".test", ".spec", "_test"}

func IsDeclaration(name string) bool {
	return common.HasExt(path.Base(name), DeclarationExts)
}

func IsTestFile(name string) bool {
	return !IsDeclaration(name) && common.HasExt(path.Base(name), SupportedExts) && common.IsTestSource(name, SupportedExts, TestSourceSuffixes)
}

func ModuleName(name string) string {
	if IsDeclaration(name) {
		return common.Stem(name, DeclarationExts)
	}
	return common.Stem(name, SupportedExts)
}

func TargetName(name string) (string, error) {
	if IsTestFile(name) {
		return common.SuffixTestName(name, SupportedExts, TestSourceSuffixes)
	}
	return common.Normalize(ModuleName(name))
}

func IsEntryFile(name string) bool {
	return !IsTestFile(name) && common.IsEntryFile(name, SupportedExts)
}

type Claimant = common.Claimant
