package staticcheck

import (
	"bytes"
	"errors"
	"fmt"
	"go/token"
	"os"
	"slices"
	"strings"
	"unicode"

	"github.com/pelletier/go-toml/v2"
	"golang.org/x/tools/go/analysis"
	"honnef.co/go/tools/analysis/lint"
	"honnef.co/go/tools/config"
	"honnef.co/go/tools/quickfix"
	"honnef.co/go/tools/simple"
	"honnef.co/go/tools/staticcheck"
	"honnef.co/go/tools/stylecheck"
	"honnef.co/go/tools/unused"
)

func allAnalyzers() []*lint.Analyzer {
	var out []*lint.Analyzer
	for _, set := range [][]*lint.Analyzer{staticcheck.Analyzers, simple.Analyzers, stylecheck.Analyzers, quickfix.Analyzers} {
		out = append(out, set...)
	}
	return append(out, reporting(unused.Analyzer))
}

func reporting(base *lint.Analyzer) *lint.Analyzer {
	wrapped := *base.Analyzer
	wrapped.Run = func(pass *analysis.Pass) (any, error) {
		result, err := base.Analyzer.Run(pass)
		if err != nil {
			return nil, err
		}
		found, ok := result.(unused.Result)
		if !ok {
			return nil, fmt.Errorf("unused returned %T", result)
		}
		used := map[token.Position]bool{}
		for _, object := range found.Used {
			used[object.Position] = true
		}
		for _, object := range found.Unused {
			if used[object.Position] {
				continue
			}
			pass.Report(analysis.Diagnostic{
				Pos:     position(pass.Fset, object.Position),
				Message: fmt.Sprintf("%s %s is unused", object.Kind, object.Name),
			})
		}
		return result, nil
	}
	return &lint.Analyzer{Doc: base.Doc, Analyzer: &wrapped}
}

func position(fset *token.FileSet, at token.Position) token.Pos {
	var pos token.Pos
	fset.Iterate(func(file *token.File) bool {
		if file.Name() != at.Filename || at.Line > file.LineCount() {
			return true
		}
		pos = file.LineStart(at.Line) + token.Pos(at.Column-1)
		return false
	})
	return pos
}

func defaultConfig() config.Config {
	cfg := config.DefaultConfig
	cfg.Checks = []string{"SA*", "U1000"}
	return cfg
}

func loadConfig(path string) (config.Config, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return config.Config{}, err
	}
	var own config.Config
	if err = toml.NewDecoder(bytes.NewReader(data)).DisallowUnknownFields().Decode(&own); err != nil {
		var unknown *toml.StrictMissingError
		if errors.As(err, &unknown) {
			return config.Config{}, fmt.Errorf("%s: unknown key\n%s", path, unknown.String())
		}
		return config.Config{}, fmt.Errorf("%s: %w", path, err)
	}
	names := checkNames(allAnalyzers())
	for _, rule := range own.Checks {
		if rule != "inherit" && len(selectChecks(names, []string{rule})) == 0 {
			return config.Config{}, fmt.Errorf("%s: no check matches %q", path, rule)
		}
	}
	return defaultConfig().Merge(own), nil
}

func selectChecks(names, rules []string) map[string]bool {
	allowed := map[string]bool{}
	for _, rule := range rules {
		on := true
		if len(rule) > 1 && rule[0] == '-' {
			on = false
			rule = rule[1:]
		}
		rule = strings.ToUpper(rule)
		switch {
		case rule == "*" || rule == "ALL":
			for _, name := range names {
				allowed[name] = on
			}
		case strings.HasSuffix(rule, "*"):
			prefix := strings.TrimSuffix(rule, "*")
			category := strings.IndexFunc(prefix, unicode.IsNumber) == -1
			for _, name := range names {
				if category {
					if i := strings.IndexFunc(name, unicode.IsNumber); i >= 0 && name[:i] == prefix {
						allowed[name] = on
					}
				} else if strings.HasPrefix(name, prefix) {
					allowed[name] = on
				}
			}
		default:
			if slices.Contains(names, rule) {
				allowed[rule] = on
			}
		}
	}
	return allowed
}

func checkNames(all []*lint.Analyzer) []string {
	names := make([]string, len(all))
	for i, a := range all {
		names[i] = strings.ToUpper(a.Analyzer.Name)
	}
	return names
}

func selectAnalyzers(cfg config.Config) []*analysis.Analyzer {
	all := allAnalyzers()
	names := checkNames(all)
	allowed := selectChecks(names, cfg.Checks)
	var out []*analysis.Analyzer
	for i, a := range all {
		if allowed[names[i]] {
			out = append(out, a.Analyzer)
		}
	}
	return out
}

var active = defaultConfig()

func configure(path string) error {
	active = defaultConfig()
	if path != "" {
		cfg, err := loadConfig(path)
		if err != nil {
			return err
		}
		active = cfg
	}
	config.Analyzer.Run = func(*analysis.Pass) (any, error) {
		cfg := active
		return &cfg, nil
	}
	return nil
}

func selected() []*analysis.Analyzer {
	return selectAnalyzers(active)
}
