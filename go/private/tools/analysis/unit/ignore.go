package unit

import (
	"fmt"
	"go/token"
	"path"
	"slices"
	"strings"

	"golang.org/x/tools/go/analysis"
	"honnef.co/go/tools/analysis/facts/directives"
	"honnef.co/go/tools/analysis/lint"
)

var LintDirective = &analysis.Analyzer{
	Name:     "lintdirective",
	Doc:      "report //lint:ignore comments without a rule and a reason",
	Requires: []*analysis.Analyzer{directives.Analyzer},
	Run:      runLintDirective,
}

func ignoreDirectives(pass *analysis.Pass) ([]lint.Directive, error) {
	found, ok := pass.ResultOf[directives.Analyzer].([]lint.Directive)
	if !ok {
		return nil, fmt.Errorf("%s: no lint directives to read", pass.Analyzer.Name)
	}
	return slices.DeleteFunc(slices.Clone(found), func(directive lint.Directive) bool {
		return directive.Command != "ignore" && directive.Command != "file-ignore"
	}), nil
}

func explained(directive lint.Directive) bool {
	return len(directive.Arguments) > 1 && strings.Join(directive.Arguments[1:], "") != ""
}

func runLintDirective(pass *analysis.Pass) (any, error) {
	found, err := ignoreDirectives(pass)
	if err != nil {
		return nil, err
	}
	for _, directive := range found {
		if !explained(directive) {
			pass.Reportf(directive.Directive.Pos(), "write the rule and the reason: //lint:%s <rule> <reason>", directive.Command)
		}
	}
	return nil, nil
}

func silences(directive lint.Directive, rule string, node, finding token.Position) bool {
	if !explained(directive) || node.Filename != finding.Filename {
		return false
	}
	if directive.Command == "ignore" && node.Line != finding.Line {
		return false
	}
	return slices.ContainsFunc(strings.Split(directive.Arguments[0], ","), func(pattern string) bool {
		matched, err := path.Match(strings.ToLower(pattern), strings.ToLower(rule))
		return err == nil && matched
	})
}

func honorIgnores(analyzer *analysis.Analyzer) {
	run := analyzer.Run
	if !slices.Contains(analyzer.Requires, directives.Analyzer) {
		analyzer.Requires = append(slices.Clone(analyzer.Requires), directives.Analyzer)
	}
	analyzer.Run = func(pass *analysis.Pass) (any, error) {
		found, err := ignoreDirectives(pass)
		if err != nil {
			return nil, err
		}
		report := pass.Report
		pass.Report = func(finding analysis.Diagnostic) {
			at := pass.Fset.Position(finding.Pos)
			for _, directive := range found {
				if silences(directive, analyzer.Name, pass.Fset.Position(directive.Node.Pos()), at) {
					return
				}
			}
			report(finding)
		}
		return run(pass)
	}
}
