package mdx

import (
	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

func NewLanguage() language.Language {
	lang := common.NewWebComponentLang("mdx", []string{".mdx"}, ParseImports)
	lang.Kinds()["mdx_library"].ResolveAttrs["links"] = true
	return lang
}

func init() { common.RegisterLanguage(NewLanguage) }
