package javascript

import (
	"path"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".js", ".jsx", ".mjs", ".cjs"}

func isSource(name string) bool {
	return common.HasExt(name, SupportedExts) && !common.IsTwirlTemplate(name)
}

func IsTestFile(name string) bool {
	return common.HasExt(path.Base(name), SupportedExts) && common.IsTestSource(name, SupportedExts, common.ScriptTestSuffixes)
}

func ModuleName(name string) string { return common.Stem(name, SupportedExts) }

func IsEntryFile(name string) bool {
	return !IsTestFile(name) && common.IsEntryFile(name, SupportedExts)
}

type Claimant = common.Claimant
