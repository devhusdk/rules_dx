package unit_test

import (
	"bytes"
	"encoding/json"
	"go/ast"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/go/private/tools/analysis/unit"

	"golang.org/x/tools/go/analysis"
)

var badFunc = &analysis.Analyzer{
	Name: "badfunc",
	Doc:  "reports functions named Bad",
	Run: func(pass *analysis.Pass) (any, error) {
		for _, file := range pass.Files {
			for _, decl := range file.Decls {
				if fn, ok := decl.(*ast.FuncDecl); ok && strings.HasPrefix(fn.Name.Name, "Bad") {
					pass.Reportf(fn.Pos(), "function Bad is forbidden")
				}
			}
		}
		return nil, nil
	},
}

var worseFunc = &analysis.Analyzer{
	Name: "worsefunc",
	Doc:  "reports functions named Worse",
	Run: func(pass *analysis.Pass) (any, error) {
		for _, file := range pass.Files {
			for _, decl := range file.Decls {
				if fn, ok := decl.(*ast.FuncDecl); ok && strings.HasPrefix(fn.Name.Name, "Worse") {
					pass.Reportf(fn.Pos(), "function Worse is forbidden")
				}
			}
		}
		return nil, nil
	},
}

var silentExit = &analysis.Analyzer{
	Name: "silentexit",
	Doc:  "exits cleanly before the driver can write a report",
	Run: func(*analysis.Pass) (any, error) {
		os.Exit(0)
		return nil, nil
	},
}

var silent, dropWorse bool

var tools = []unit.Tool{
	{
		Name: "bad",
		Configure: func(config string) error {
			silent = config == "silent"
			return nil
		},
		Analyzers: func() []*analysis.Analyzer {
			if silent {
				return []*analysis.Analyzer{silentExit}
			}
			return []*analysis.Analyzer{badFunc, unit.LintDirective}
		},
	},
	{
		Name: "worse",
		Configure: func(config string) error {
			dropWorse = config == "drop"
			return nil
		},
		Analyzers: func() []*analysis.Analyzer { return []*analysis.Analyzer{worseFunc} },
		Filter: func(tree unit.Tree) unit.Tree {
			if dropWorse {
				return unit.Tree{}
			}
			return tree
		},
	},
}

func TestMain(m *testing.M) {
	if os.Getenv(unit.ChildEnv) != "" {
		os.Exit(unit.Run("unit", tools, os.Args[1:], os.Stderr))
	}
	os.Exit(m.Run())
}

type report map[string]map[string]json.RawMessage

func write(t *testing.T, dir, name, body string) string {
	t.Helper()
	path := filepath.Join(dir, name)
	if err := os.WriteFile(path, []byte(body), 0o644); err != nil {
		t.Fatal(err)
	}
	return path
}

func configFile(t *testing.T, cfg unit.Config) string {
	t.Helper()
	cfg.ImportPath = "example.com/p"
	cfg.GOOS = "linux"
	cfg.GOARCH = "amd64"
	raw, err := json.Marshal(cfg)
	if err != nil {
		t.Fatal(err)
	}
	return write(t, t.TempDir(), "cfg.json", string(raw))
}

func readReport(t *testing.T, path string) (report, string) {
	t.Helper()
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var got report
	if err = json.Unmarshal(raw, &got); err != nil {
		t.Fatalf("bad report %q: %v", raw, err)
	}
	return got, string(raw)
}

func runUnit(t *testing.T, cfg unit.Config) (report, string) {
	t.Helper()
	path := filepath.Join(t.TempDir(), "bad.json")
	var errOut bytes.Buffer
	if code := unit.Run("unit", tools, []string{"-bad", path, configFile(t, cfg)}, &errOut); code != 0 {
		t.Fatalf("exit %d: %s", code, errOut.String())
	}
	return readReport(t, path)
}

func runBoth(t *testing.T, cfg unit.Config, extra ...string) (report, report) {
	t.Helper()
	dir := t.TempDir()
	badPath, worsePath := filepath.Join(dir, "bad.json"), filepath.Join(dir, "worse.json")
	var errOut bytes.Buffer
	args := append([]string{"-bad", badPath, "-worse", worsePath}, extra...)
	if code := unit.Run("unit", tools, append(args, configFile(t, cfg)), &errOut); code != 0 {
		t.Fatalf("exit %d: %s", code, errOut.String())
	}
	bad, _ := readReport(t, badPath)
	worse, _ := readReport(t, worsePath)
	return bad, worse
}

func TestReportsFindingsAndFiltersOwnedFiles(t *testing.T) {
	dir := t.TempDir()
	owned := write(t, dir, "a.go", "package p\n\nfunc Bad() {}\n")
	other := write(t, dir, "c.go", "package p\n\nfunc Bad2() {}\n")
	got, _ := runUnit(t, unit.Config{GoFiles: []string{owned, other}, OwnedFiles: []string{owned}})
	var list []map[string]string
	if err := json.Unmarshal(got["example.com/p"]["badfunc"], &list); err != nil {
		t.Fatalf("%s: %v", got["example.com/p"]["badfunc"], err)
	}
	if len(list) != 1 || !strings.HasPrefix(list[0]["posn"], owned+":") {
		t.Fatalf("want one finding in %s, got %v", owned, list)
	}
}

func TestFiltersByBuildConstraints(t *testing.T) {
	dir := t.TempDir()
	plain := write(t, dir, "a.go", "package p\n")
	suffix := write(t, dir, "a_windows.go", "package p\n\nfunc Bad() {}\n")
	tagged := write(t, dir, "b.go", "//go:build special\n\npackage p\n\nfunc Bad() {}\n")
	got, raw := runUnit(t, unit.Config{GoFiles: []string{plain, suffix, tagged}})
	if _, ok := got["example.com/p"]["badfunc"]; ok {
		t.Fatalf("filtered files were analyzed: %s", raw)
	}
	got, _ = runUnit(t, unit.Config{GoFiles: []string{plain, tagged}, Tags: []string{"special"}})
	if _, ok := got["example.com/p"]["badfunc"]; !ok {
		t.Fatal("tagged file was not analyzed")
	}
}

func TestLintIgnoreSilencesFindings(t *testing.T) {
	for name, tc := range map[string]struct {
		source string
		want   int
	}{
		"rule and reason":        {"package p\n\n//lint:ignore badfunc kept for old callers\nfunc Bad() {}\n", 0},
		"one of several rules":   {"package p\n\n//lint:ignore other,BADFUNC kept for old callers\nfunc Bad() {}\n", 0},
		"pattern":                {"package p\n\n//lint:ignore bad* kept for old callers\nfunc Bad() {}\n", 0},
		"whole file":             {"//lint:file-ignore badfunc generated by hand\n\npackage p\n\nfunc Bad() {}\n\nfunc Bad2() {}\n", 0},
		"no reason":              {"package p\n\n//lint:ignore badfunc\nfunc Bad() {}\n", 1},
		"empty reason":           {"package p\n\n//lint:ignore badfunc \nfunc Bad() {}\n", 1},
		"another rule":           {"package p\n\n//lint:ignore other kept for old callers\nfunc Bad() {}\n", 1},
		"only the next function": {"package p\n\n//lint:ignore badfunc kept for old callers\nfunc Bad() {}\n\nfunc Bad2() {}\n", 1},
	} {
		file := write(t, t.TempDir(), "a.go", tc.source)
		got, raw := runUnit(t, unit.Config{GoFiles: []string{file}})
		var list []json.RawMessage
		if found, ok := got["example.com/p"]["badfunc"]; ok {
			if err := json.Unmarshal(found, &list); err != nil {
				t.Fatalf("%s: %s: %v", name, raw, err)
			}
		}
		if len(list) != tc.want {
			t.Errorf("%s: want %d findings, got %s", name, tc.want, raw)
		}
	}
}

func TestLintDirectiveWantsAReason(t *testing.T) {
	file := write(t, t.TempDir(), "a.go", "package p\n\n//lint:ignore badfunc\nfunc Bad() {}\n\n//lint:ignore badfunc kept for old callers\nfunc Bad2() {}\n")
	got, raw := runUnit(t, unit.Config{GoFiles: []string{file}})
	var list []map[string]string
	if err := json.Unmarshal(got["example.com/p"]["lintdirective"], &list); err != nil {
		t.Fatalf("%s: %v", raw, err)
	}
	if len(list) != 1 || list[0]["posn"] != file+":3:1" {
		t.Fatalf("want one finding at %s:3:1, got %s", file, raw)
	}
}

func TestCompilerErrorsBecomeDiagnostics(t *testing.T) {
	dir := t.TempDir()
	for name, tc := range map[string]struct{ body, posn, message string }{
		"type":   {"package p\n\nvar x int = \"s\"\n", ":3:13", "cannot use"},
		"syntax": {"package p\n\nfunc Bad( {\n", ":3:11", "expected"},
	} {
		src := write(t, dir, name+".go", tc.body)
		got, _ := runUnit(t, unit.Config{GoFiles: []string{src}, OwnedFiles: []string{src}})
		var list []map[string]string
		if err := json.Unmarshal(got["example.com/p"][unit.TypecheckRule], &list); err != nil {
			t.Fatalf("%s: %s: %v", name, got["example.com/p"][unit.TypecheckRule], err)
		}
		if len(list) == 0 || list[0]["posn"] != src+tc.posn || !strings.Contains(list[0]["message"], tc.message) {
			t.Fatalf("%s: want %s%s %q, got %v", name, src, tc.posn, tc.message, list)
		}
	}
}

func TestTypeErrorOnlyInUnownedFilesFailsThePackage(t *testing.T) {
	dir := t.TempDir()
	owned := write(t, dir, "a.go", "package p\n\nfunc Bad() {}\n")
	generated := write(t, dir, "g.go", "package p\n\nvar x int = \"s\"\n")
	got, raw := runUnit(t, unit.Config{GoFiles: []string{owned, generated}, OwnedFiles: []string{owned}})
	var fail struct{ Error string }
	if err := json.Unmarshal(got["example.com/p"]["bad"], &fail); err != nil || !strings.Contains(fail.Error, generated+":3:13: ") {
		t.Fatalf("want an error naming %s, got %s", generated, raw)
	}
}

func TestNoFilesIsEmptyReport(t *testing.T) {
	got, _ := runUnit(t, unit.Config{})
	if len(got["example.com/p"]) != 0 {
		t.Fatalf("want empty report, got %v", got)
	}
}

func rules(got report) []string {
	return slices.Sorted(maps.Keys(got["example.com/p"]))
}

func TestEachToolReportsOnlyItsOwnAnalyzers(t *testing.T) {
	file := write(t, t.TempDir(), "a.go", "package p\n\nfunc Bad() {}\n\nfunc Worse() {}\n")
	bad, worse := runBoth(t, unit.Config{GoFiles: []string{file}})
	if got := rules(bad); !slices.Equal(got, []string{"badfunc"}) {
		t.Errorf("bad reports %v", got)
	}
	if got := rules(worse); !slices.Equal(got, []string{"worsefunc"}) {
		t.Errorf("worse reports %v", got)
	}
}

func TestOnlyRequestedToolsRun(t *testing.T) {
	file := write(t, t.TempDir(), "a.go", "package p\n\nfunc Bad() {}\n\nfunc Worse() {}\n")
	got, raw := runUnit(t, unit.Config{GoFiles: []string{file}})
	if !slices.Equal(rules(got), []string{"badfunc"}) {
		t.Fatalf("want only badfunc, got %s", raw)
	}
}

func TestNoRequestedToolIsAUsageError(t *testing.T) {
	var errOut bytes.Buffer
	if code := unit.Run("unit", tools, []string{configFile(t, unit.Config{})}, &errOut); code != 2 {
		t.Fatalf("exit %d: %s", code, errOut.String())
	}
}

func TestConfigReachesOnlyItsTool(t *testing.T) {
	file := write(t, t.TempDir(), "a.go", "package p\n\nfunc Bad() {}\n\nfunc Worse() {}\n")
	bad, worse := runBoth(t, unit.Config{GoFiles: []string{file}}, "-worse-config", "drop")
	if got := rules(worse); len(got) != 0 {
		t.Errorf("Filter kept %v", got)
	}
	if got := rules(bad); !slices.Equal(got, []string{"badfunc"}) {
		t.Errorf("bad reports %v", got)
	}
}

func TestPackageFailuresReachEveryReport(t *testing.T) {
	broken := write(t, t.TempDir(), "a.go", "package p\n\nvar x int = \"s\"\n")
	bad, worse := runBoth(t, unit.Config{GoFiles: []string{broken}})
	for name, got := range map[string]report{"bad": bad, "worse": worse} {
		if !slices.Equal(rules(got), []string{unit.TypecheckRule}) {
			t.Errorf("%s reports %v for a type error", name, rules(got))
		}
	}
	missing := write(t, t.TempDir(), "a.go", "package p\n\nimport _ \"example.com/missing\"\n")
	bad, worse = runBoth(t, unit.Config{GoFiles: []string{missing}})
	for name, got := range map[string]report{"bad": bad, "worse": worse} {
		var fail struct{ Error string }
		if err := json.Unmarshal(got["example.com/p"][name], &fail); err != nil || fail.Error == "" {
			t.Errorf("%s: want error entry, got %v (%v)", name, got, err)
		}
	}
}

func TestExternalTestPackageIsSeparatePass(t *testing.T) {
	dir := t.TempDir()
	internal := write(t, dir, "a.go", "package p\n\nfunc Bad() {}\n")
	external := write(t, dir, "a_test.go", "package p_test\n\nfunc BadTest() {}\n")
	got, raw := runUnit(t, unit.Config{GoFiles: []string{internal, external}})
	var list []map[string]string
	if err := json.Unmarshal(got["example.com/p"]["badfunc"], &list); err != nil {
		t.Fatalf("%s: %v", raw, err)
	}
	files := map[string]bool{}
	for _, d := range list {
		file := d["posn"]
		for range 2 {
			if i := strings.LastIndex(file, ":"); i >= 0 {
				file = file[:i]
			}
		}
		files[file] = true
	}
	if len(list) != 2 || !files[internal] || !files[external] {
		t.Fatalf("want one finding in each package, got %s", raw)
	}
}

func TestCgoFilesAreCheckedOnTheirProcessedSources(t *testing.T) {
	t.Chdir(t.TempDir())
	if err := os.MkdirAll(filepath.Join("pkg", "b.a.cgo"), 0o755); err != nil {
		t.Fatal(err)
	}
	write(t, "pkg", "a.go", "package p\n\nfunc Worse() int { return Bad() }\n")
	write(t, "pkg", "b.go", "package p\n\nimport \"C\"\n\nfunc Bad() int { return int(C.one()) }\n")
	plain, cgo := "pkg/a.go", "pkg/b.go"
	processed := "pkg/b.a.cgo"
	write(t, processed, "b.cgo1.go", "//line "+cgo+":1:1\npackage p\n\nimport _ \"unsafe\"\n\nfunc Bad() int { return /*line :5:26*/_Cfunc_one() }\n")
	write(t, processed, "_cgo_gotypes.go", "package p\n\nfunc _Cfunc_one() int { return 1 }\n\nfunc BadGenerated() {}\n")
	got, raw := runUnit(t, unit.Config{GoFiles: []string{plain, cgo}, OwnedFiles: []string{plain, cgo}, Cgo: true, CgoGoSrcs: processed})
	var list []map[string]string
	if err := json.Unmarshal(got["example.com/p"]["badfunc"], &list); err != nil {
		t.Fatalf("%s: %v", raw, err)
	}
	if len(list) != 1 || list[0]["posn"] != cgo+":5:1" {
		t.Fatalf("want one finding at %s:5:1, got %s", cgo, raw)
	}
}

func TestMissingReportFailsInsteadOfRecordingAnError(t *testing.T) {
	dir := t.TempDir()
	file := write(t, dir, "a.go", "package p\n")
	reportPath := filepath.Join(dir, "report.json")
	var errOut bytes.Buffer
	code := unit.Run("unit", tools, []string{"-bad", reportPath, "-bad-config", "silent", configFile(t, unit.Config{GoFiles: []string{file}})}, &errOut)
	if code == 0 {
		t.Fatalf("a run without a report exited 0: %s", errOut.String())
	}
	if _, statErr := os.Stat(reportPath); statErr == nil {
		t.Fatal("a run without a report still wrote a report")
	}
	if !strings.Contains(errOut.String(), "no report") {
		t.Fatalf("stderr does not name the missing report: %q", errOut.String())
	}
}

func TestExportFilePrefersThePackageFileAndFallsBackToTheStdlib(t *testing.T) {
	dir := t.TempDir()
	if err := os.MkdirAll(filepath.Join(dir, "net"), 0o755); err != nil {
		t.Fatal(err)
	}
	http := write(t, filepath.Join(dir, "net"), "http.a", "x")
	cfg := &unit.Config{StdlibDir: dir, PackageFile: map[string]string{"a/b": "/b.a"}}
	for path, want := range map[string]string{"net/http": http, "a/b": "/b.a", "fmt": ""} {
		if got := unit.ExportFile(cfg, path); got != want {
			t.Errorf("%s: want %q, got %q", path, want, got)
		}
	}
}
