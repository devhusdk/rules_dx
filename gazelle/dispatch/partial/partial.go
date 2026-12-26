package partial

import (
	"context"

	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/dispatch"
)

type dispatchLanguage interface {
	language.Language
	language.LifecycleManager
}

type partialLang struct{ dispatchLanguage }

func NewLanguage() language.Language {
	return partialLang{common.MustAs[dispatchLanguage](dispatch.NewLanguage())}
}

func (partialLang) AfterResolvingDeps(context.Context) { common.Errors.Take() }
