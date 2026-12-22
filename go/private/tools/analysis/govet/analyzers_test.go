package govet

import (
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"slices"
	"testing"

	"golang.org/x/tools/go/analysis"
	"golang.org/x/tools/go/analysis/passes/inspect"
	"golang.org/x/tools/go/ast/inspector"
)

type stubImporter map[string]string

var stubs = stubImporter{
	"context":                 "package context\n\ntype CancelFunc func()\n\nfunc Cancel() CancelFunc { return nil }\n",
	"crypto/tls":              "package tls\n\ntype Config struct {\n\tInsecureSkipVerify bool\n\tVerifyConnection func() error\n}\n",
	"io":                      "package io\n\ntype Closer interface{ Close() error }\n\ntype ReadCloser interface{ Closer }\n",
	"log":                     "package log\n\ntype Logger struct{}\n\nfunc (*Logger) Fatalf(string) {}\n\nfunc Fatal(...any) {}\n\nfunc Print(...any) {}\n",
	"os":                      "package os\n\ntype File struct{}\n\nfunc (*File) Close() error { return nil }\n\nfunc Exit(int) {}\n\nfunc RemoveAll(string) error { return nil }\n",
	"sync":                    "package sync\n\ntype Mutex struct{}\n\nfunc (*Mutex) Unlock() {}\n",
	"golang.org/x/crypto/ssh": "package ssh\n\nfunc InsecureIgnoreHostKey() func() error { return nil }\n",
}

func (s stubImporter) Import(path string) (*types.Package, error) {
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, path+".go", s[path], 0)
	if err != nil {
		return nil, err
	}
	return new(types.Config).Check(path, fset, []*ast.File{file}, nil)
}

func findingLines(t *testing.T, analyzer *analysis.Analyzer, name, source string) []int {
	t.Helper()
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, name, source, 0)
	if err != nil {
		t.Fatal(err)
	}
	files := []*ast.File{file}
	info := &types.Info{
		Defs:       map[*ast.Ident]types.Object{},
		Selections: map[*ast.SelectorExpr]*types.Selection{},
		Types:      map[ast.Expr]types.TypeAndValue{},
		Uses:       map[*ast.Ident]types.Object{},
	}
	pkg, err := (&types.Config{Importer: stubs}).Check("p", fset, files, info)
	if err != nil {
		t.Fatal(err)
	}
	var lines []int
	pass := &analysis.Pass{
		Analyzer:  analyzer,
		Files:     files,
		Fset:      fset,
		Pkg:       pkg,
		Report:    func(d analysis.Diagnostic) { lines = append(lines, fset.Position(d.Pos).Line) },
		ResultOf:  map[*analysis.Analyzer]any{inspect.Analyzer: inspector.New(files)},
		TypesInfo: info,
	}
	if _, err = analyzer.Run(pass); err != nil {
		t.Fatal(err)
	}
	return lines
}

type analyzerCase struct {
	name   string
	file   string
	source string
	want   []int
}

func checkCases(t *testing.T, analyzer *analysis.Analyzer, cases []analyzerCase) {
	t.Helper()
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := findingLines(t, analyzer, tc.file, tc.source); !slices.Equal(got, tc.want) {
				t.Errorf("findings on lines %v, want %v", got, tc.want)
			}
		})
	}
}

func TestExitdefer(t *testing.T) {
	checkCases(t, exitdefer, []analyzerCase{
		{"exit after a cleanup", "a.go", `package p

import "os"

func run() {
	defer os.RemoveAll("tmp")
	os.Exit(1)
}
`, []int{7}},
		{"fatal in a nested block", "a.go", `package p

import (
	"log"
	"os"
)

func run(failed bool) {
	defer os.RemoveAll("tmp")
	if failed {
		new(log.Logger).Fatalf("failed")
	}
}
`, []int{11}},
		{"one finding for two defers", "a.go", `package p

import "os"

func run() {
	defer os.RemoveAll("a")
	defer os.RemoveAll("b")
	os.Exit(1)
}
`, []int{8}},
		{"function literal with a cleanup", "a.go", `package p

import (
	"log"
	"os"
)

func run() {
	defer func() { log.Print(os.RemoveAll("tmp")) }()
	log.Fatal("failed")
}
`, []int{10}},
		{"unknown function value", "a.go", `package p

import "os"

func run(cleanup func()) {
	defer cleanup()
	os.Exit(1)
}
`, []int{7}},
		{"in a test main", "a_test.go", `package p

import "os"

func testMain(run func() int) {
	defer os.RemoveAll("tmp")
	os.Exit(run())
}
`, []int{7}},
		{"exit before the defer", "a.go", `package p

import "os"

func run(failed bool) {
	if failed {
		os.Exit(1)
	}
	defer os.RemoveAll("tmp")
}
`, nil},
		{"defer in a block that ended", "a.go", `package p

import "os"

func run(temporary bool) {
	if temporary {
		defer os.RemoveAll("tmp")
	}
	os.Exit(1)
}
`, nil},
		{"exit in a function literal", "a.go", `package p

import "os"

func run(onSignal func(func())) {
	defer os.RemoveAll("tmp")
	onSignal(func() { os.Exit(1) })
}
`, nil},
		{"released by the exit itself", "a.go", `package p

import (
	"context"
	"io"
	"log"
	"os"
	"sync"
)

func run(file *os.File, body io.ReadCloser, mu *sync.Mutex) {
	cancel := context.Cancel()
	defer cancel()
	defer file.Close()
	defer body.Close()
	defer mu.Unlock()
	defer func() { _ = file.Close() }()
	defer func() { _ = recover() }()
	log.Fatal("failed")
}
`, nil},
	})
}

func TestInsecuretls(t *testing.T) {
	checkCases(t, insecuretls, []analyzerCase{
		{"literal", "a.go", `package p

import "crypto/tls"

var config = &tls.Config{
	InsecureSkipVerify: true,
}
`, []int{6}},
		{"assignment", "a.go", `package p

import "crypto/tls"

func relax(config *tls.Config) {
	config.InsecureSkipVerify = true
}
`, []int{6}},
		{"ssh host key", "a.go", `package p

import "golang.org/x/crypto/ssh"

var check = ssh.InsecureIgnoreHostKey()
`, []int{5}},
		{"verification stays on", "a.go", `package p

import "crypto/tls"

var config = &tls.Config{InsecureSkipVerify: false}
`, nil},
		{"the user decides", "a.go", `package p

import "crypto/tls"

func config(insecure bool) *tls.Config {
	return &tls.Config{InsecureSkipVerify: insecure}
}
`, nil},
		{"own verification", "a.go", `package p

import "crypto/tls"

func config(verify func() error) *tls.Config {
	return &tls.Config{InsecureSkipVerify: true, VerifyConnection: verify}
}
`, nil},
		{"same field name in another type", "a.go", `package p

type options struct{ InsecureSkipVerify bool }

var defaults = options{InsecureSkipVerify: true}
`, nil},
		{"test file", "a_test.go", `package p

import "crypto/tls"

var config = &tls.Config{InsecureSkipVerify: true}
`, nil},
	})
}
