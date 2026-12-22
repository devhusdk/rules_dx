/* Package errcheck provides the errcheck analyzer. */
package errcheck

import (
	"rules_dx/go/private/tools/analysis/unit"

	"github.com/kisielk/errcheck/errcheck"
	"golang.org/x/tools/go/analysis"
)

var enabledFlags = []string{"blank", "assert"}

func configure(exclude string) error {
	for _, name := range enabledFlags {
		if err := errcheck.Analyzer.Flags.Set(name, "true"); err != nil {
			return err
		}
	}
	return errcheck.Analyzer.Flags.Set("exclude", exclude)
}

/* Tool runs errcheck; its config is an exclude file. */
var Tool = unit.Tool{
	Name:      "errcheck",
	Configure: configure,
	Analyzers: func() []*analysis.Analyzer { return []*analysis.Analyzer{errcheck.Analyzer} },
}
