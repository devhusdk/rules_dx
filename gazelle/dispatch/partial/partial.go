package partial

import (
	"context"
	"slices"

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

func (l partialLang) AfterResolvingDeps(ctx context.Context) {
	common.Errors.Add(slices.DeleteFunc(common.Errors.Take(), func(err common.GenerationError) bool {
		return err.Kind == common.KindUnresolvedImport || err.Kind == common.KindAmbiguousImport
	})...)
	l.dispatchLanguage.AfterResolvingDeps(ctx)
}
