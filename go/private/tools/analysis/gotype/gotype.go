package gotype

import (
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"go/ast"
	"go/importer"
	"go/parser"
	"go/scanner"
	"go/token"
	"go/types"
	"io"
	"log"
	"os"
	"strings"

	"github.com/devhusdk/rules_dx/go/private/tools/analysis/unit"
)

type diagnostic struct {
	Posn    string `json:"posn"`
	Message string `json:"message"`
}

type failure struct {
	Error string `json:"error"`
}

type result struct {
	diagnostics map[string][]diagnostic
	failure     string
}

func (r result) MarshalJSON() ([]byte, error) {
	if r.failure != "" {
		return json.Marshal(map[string]any{"typecheck": failure{Error: r.failure}})
	}
	out := map[string]any{}
	for rule, list := range r.diagnostics {
		out[rule] = list
	}
	return json.Marshal(out)
}

type resolver struct {
	cfg      *unit.Config
	inner    types.ImporterFrom
	override map[string]*types.Package
	missing  []string
}

func (r *resolver) Import(path string) (*types.Package, error) {
	return r.ImportFrom(path, "", 0)
}

func (r *resolver) ImportFrom(path, _ string, _ types.ImportMode) (*types.Package, error) {
	if path == "unsafe" {
		return types.Unsafe, nil
	}
	path = r.resolve(path)
	if pkg, ok := r.override[path]; ok {
		return pkg, nil
	}
	pkg, err := r.inner.ImportFrom(path, "", 0)
	if err != nil {
		r.missing = append(r.missing, err.Error())
	}
	return pkg, err
}

func (r *resolver) resolve(path string) string {
	if mapped, ok := r.cfg.ImportMap[path]; ok {
		return mapped
	}
	return path
}

func newResolver(fset *token.FileSet, cfg *unit.Config) *resolver {
	lookup := func(path string) (io.ReadCloser, error) {
		file := unit.ExportFile(cfg, path)
		if file == "" {
			return nil, fmt.Errorf("no export data for %q", path)
		}
		return os.Open(file)
	}
	inner, ok := importer.ForCompiler(fset, "gc", lookup).(types.ImporterFrom)
	if !ok {
		panic("gc importer does not implement types.ImporterFrom")
	}
	return &resolver{cfg: cfg, inner: inner, override: map[string]*types.Package{}}
}

func position(fset *token.FileSet, pos token.Pos) string {
	p := fset.Position(pos)
	return fmt.Sprintf("%s:%d:%d", p.Filename, p.Line, p.Column)
}

func syntaxDiagnostics(err error) []diagnostic {
	var list scanner.ErrorList
	if !errors.As(err, &list) {
		return []diagnostic{{Posn: "-:1:1", Message: err.Error()}}
	}
	out := make([]diagnostic, 0, len(list))
	for _, e := range list {
		out = append(out, diagnostic{
			Posn:    fmt.Sprintf("%s:%d:%d", e.Pos.Filename, e.Pos.Line, max(e.Pos.Column, 1)),
			Message: e.Msg,
		})
	}
	return out
}

func check(cfg *unit.Config) result {
	if cfg.GoVersion != "" && !strings.HasPrefix(cfg.GoVersion, "go") {
		return result{failure: fmt.Sprintf("invalid GoVersion %q", cfg.GoVersion)}
	}
	files, err := unit.MatchedFiles(cfg)
	if err != nil {
		return result{failure: err.Error()}
	}
	fset := token.NewFileSet()
	var syntax []diagnostic
	var internal, external []*ast.File
	for _, path := range files {
		file, parseErr := parser.ParseFile(fset, path, nil, parser.SkipObjectResolution|parser.AllErrors)
		if parseErr != nil {
			syntax = append(syntax, syntaxDiagnostics(parseErr)...)
		}
		if file == nil {
			continue
		}
		if strings.HasSuffix(file.Name.Name, "_test") && strings.HasSuffix(path, "_test.go") {
			external = append(external, file)
		} else {
			internal = append(internal, file)
		}
	}
	if len(syntax) > 0 {
		return result{diagnostics: map[string][]diagnostic{"syntax": syntax}}
	}
	owned := map[string]bool{}
	for _, path := range cfg.OwnedFiles {
		owned[path] = true
	}
	var typed []diagnostic
	unowned := ""
	collect := func(err error) {
		var terr types.Error
		if !errors.As(err, &terr) {
			typed = append(typed, diagnostic{Posn: "-:1:1", Message: err.Error()})
			return
		}
		name := terr.Fset.Position(terr.Pos).Filename
		if len(owned) > 0 && !owned[name] {
			if unowned == "" {
				unowned = position(terr.Fset, terr.Pos) + ": " + terr.Msg
			}
			return
		}
		typed = append(typed, diagnostic{Posn: position(terr.Fset, terr.Pos), Message: terr.Msg})
	}
	res := newResolver(fset, cfg)
	conf := types.Config{
		Error:       collect,
		FakeImportC: true,
		GoVersion:   cfg.GoVersion,
		Importer:    res,
		Sizes:       types.SizesFor("gc", cfg.GOARCH),
	}
	typecheck := func(path string, files []*ast.File) *types.Package {
		pkg, checkErr := conf.Check(path, fset, files, nil)
		if checkErr != nil && len(typed) == 0 {
			collect(checkErr)
		}
		return pkg
	}
	if len(internal) > 0 || len(external) == 0 {
		tested := res.resolve(cfg.ImportPath)
		if pkg := typecheck(cfg.ImportPath, internal); pkg != nil && unit.ExportFile(cfg, tested) == "" {
			res.override[tested] = pkg
		}
	}
	if len(external) > 0 {
		typecheck(cfg.ImportPath+"_test", external)
	}
	if len(res.missing) > 0 {
		return result{failure: res.missing[0]}
	}
	if len(typed) == 0 && unowned != "" {
		return result{failure: unowned}
	}
	if len(typed) == 0 {
		return result{diagnostics: map[string][]diagnostic{}}
	}
	return result{diagnostics: map[string][]diagnostic{"typecheck": typed}}
}

func run(configPath, outPath string) error {
	raw, err := os.ReadFile(configPath)
	if err != nil {
		return err
	}
	var cfg unit.Config
	if err = json.Unmarshal(raw, &cfg); err != nil {
		return fmt.Errorf("parse config: %w", err)
	}
	if cfg.ImportPath == "" {
		return errors.New("config has no ImportPath")
	}
	res := check(&cfg)
	encoded, err := json.Marshal(map[string]result{cfg.ImportPath: res})
	if err != nil {
		return err
	}
	if outPath == "" {
		_, err = os.Stdout.Write(append(encoded, '\n'))
		return err
	}
	return os.WriteFile(outPath, append(encoded, '\n'), 0o644)
}

func Main(args []string, stderr io.Writer) int {
	flags := flag.NewFlagSet("gotype", flag.ContinueOnError)
	flags.SetOutput(stderr)
	out := flags.String("out", "", "write the JSON report to this file")
	if err := flags.Parse(args); err != nil {
		return 2
	}
	if flags.NArg() != 1 {
		log.New(stderr, "", 0).Println("usage: gotype [-out FILE] CONFIG")
		return 2
	}
	if err := run(flags.Arg(0), *out); err != nil {
		log.New(stderr, "", 0).Println("gotype:", err)
		return 1
	}
	return 0
}
