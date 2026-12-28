package vue

import (
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const runtime = "vue"

func NewLanguage() language.Language {
	return common.NewWebComponentLang("vue", []string{".vue"}, componentImports)
}

func componentImports(content []byte, dir string) []common.ImportRef {
	refs := common.ParseScriptImports(content, dir)
	if slices.ContainsFunc(refs, func(ref common.ImportRef) bool { return !ref.Relative && ref.Root == runtime }) {
		return refs
	}
	return append(refs, common.ImportRef{Spec: runtime, Root: runtime, Optional: true})
}

func init() { common.RegisterLanguage(NewLanguage) }
