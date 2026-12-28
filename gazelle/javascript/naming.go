package javascript

import "github.com/devhusdk/rules_dx/gazelle/common"

var SupportedExts = []string{".js", ".jsx", ".mjs", ".cjs"}

func isSource(name string) bool {
	return common.HasExt(name, SupportedExts) && !common.IsTwirlTemplate(name)
}

func IsTestFile(name string) bool {
	return common.IsScriptTest(name, SupportedExts)
}

func ModuleName(name string) string { return common.Stem(name, SupportedExts) }

func IsEntryFile(name string) bool {
	return !IsTestFile(name) && common.IsEntryFile(name, SupportedExts)
}

type Claimant = common.Claimant
