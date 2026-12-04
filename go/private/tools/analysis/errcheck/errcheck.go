// Package errcheck runs errcheck as a dx analysis tool.
package errcheck

import (
	"flag"
	"io"
	"rules_dx/go/private/tools/analysis/unit"

	"github.com/kisielk/errcheck/errcheck"
	"golang.org/x/tools/go/analysis"
)

var enabledFlags = []string{"blank", "assert"}

func configure(extra []string) error {
	flags := flag.NewFlagSet("errcheck", flag.ContinueOnError)
	exclude := flags.String("exclude", "", "errcheck exclude file")
	if err := flags.Parse(extra); err != nil {
		return err
	}
	for _, name := range enabledFlags {
		if err := errcheck.Analyzer.Flags.Set(name, "true"); err != nil {
			return err
		}
	}
	if *exclude == "" {
		return nil
	}
	return errcheck.Analyzer.Flags.Set("exclude", *exclude)
}

func Main(args []string, stdout, stderr io.Writer) int {
	opts := unit.Options{Configure: configure}
	return unit.Run("errcheck", []*analysis.Analyzer{errcheck.Analyzer}, opts, args, stdout, stderr)
}
