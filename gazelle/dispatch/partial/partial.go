package partial

import (
	"encoding/json"
	"fmt"
	"os"

	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/dispatch"
)

const envReport = "PARTIAL_GAZELLE_REPORT"

type failure struct {
	Package string `json:"package"`
	Error   string `json:"error"`
}

type report struct {
	Updated  []string  `json:"updated"`
	Failures []failure `json:"failures"`
}

func NewLanguage() language.Language { return dispatch.NewFilteredLanguage(recordRun) }

func recordRun(updated []string, errs []common.GenerationError) []common.GenerationError {
	run := report{Updated: append([]string{}, updated...), Failures: []failure{}}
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
		run.Failures = append(run.Failures, failure{Package: pkg.Rel, Error: common.Report([]common.GenerationError{err})[0]})
	}
	if err := run.write(); err != nil {
		fatal = append(fatal, common.GenerationError{Message: err.Error()})
	}
	return fatal
}

func (r report) write() error {
	path := os.Getenv(envReport)
	if path == "" {
		return fmt.Errorf("%s names no file for the report", envReport)
	}
	data, err := json.Marshal(r)
	if err != nil {
		return err
	}
	return os.WriteFile(path, data, 0o600)
}
