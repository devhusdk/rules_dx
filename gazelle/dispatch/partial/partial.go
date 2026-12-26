package partial

import (
	"encoding/json"
	"fmt"
	"os"

	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/dispatch"
)

const envFailures = "PARTIAL_GAZELLE_FAILURES"

type failure struct {
	Package string `json:"package"`
	Error   string `json:"error"`
}

func NewLanguage() language.Language { return dispatch.NewFilteredLanguage(recordFailures) }

func recordFailures(errs []common.GenerationError) []common.GenerationError {
	failures := []failure{}
	var fatal []common.GenerationError
	for _, err := range errs {
		if err.Kind == common.KindUnresolvedImport || err.Kind == common.KindAmbiguousImport {
			continue
		}
		pkg := err.Generating
		if !pkg.Known {
			pkg = err.Package
		}
		if !pkg.Known {
			fatal = append(fatal, err)
			continue
		}
		failures = append(failures, failure{Package: pkg.Rel, Error: common.Report([]common.GenerationError{err})[0]})
	}
	if err := writeFailures(failures); err != nil {
		fatal = append(fatal, common.GenerationError{Message: err.Error()})
	}
	return fatal
}

func writeFailures(failures []failure) error {
	path := os.Getenv(envFailures)
	if path == "" {
		return fmt.Errorf("%s names no file for the packages that failed", envFailures)
	}
	data, err := json.Marshal(failures)
	if err != nil {
		return err
	}
	return os.WriteFile(path, data, 0o600)
}
