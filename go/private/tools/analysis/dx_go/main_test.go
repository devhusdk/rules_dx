package main

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/go/private/tools/analysis/unit"
)

func TestMain(m *testing.M) {
	if os.Getenv(unit.ChildEnv) != "" {
		os.Exit(run(os.Args, os.Stdout, os.Stderr))
	}
	os.Exit(m.Run())
}

func TestToolName(t *testing.T) {
	for argv0, want := range map[string]string{
		"/bin/dx_golint":                  "dx_golint",
		"out/dx_gotype.exe":               "dx_gotype",
		"dx-modfmt":                       "dx_modfmt",
		"bazel-out/k8-opt-exec/bin/dx_go": "dx_go",
	} {
		if got := toolName(argv0); got != want {
			t.Errorf("toolName(%q) = %q, want %q", argv0, got, want)
		}
	}
}

func TestDispatchesOnArgv0(t *testing.T) {
	path := filepath.Join(t.TempDir(), "go.mod")
	if err := os.WriteFile(path, []byte("module   example.com/a\ngo 1.22\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	var out, errOut bytes.Buffer
	if code := run([]string{"/x/dx_modfmt", "-c", "-l", path}, &out, &errOut); code != 1 {
		t.Fatalf("code = %d, stderr = %s", code, errOut.String())
	}
	if !strings.Contains(out.String(), path) {
		t.Errorf("stdout = %q, want the unformatted file listed", out.String())
	}
}

func TestDispatchesOnSubcommand(t *testing.T) {
	path := filepath.Join(t.TempDir(), "go.mod")
	if err := os.WriteFile(path, []byte("module example.com/a\n\ngo 1.22\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	var out, errOut bytes.Buffer
	if code := run([]string{"/x/dx_go", "dx_modfmt", "-c", "-l", path}, &out, &errOut); code != 0 {
		t.Fatalf("code = %d, stderr = %s", code, errOut.String())
	}
}

func TestSubcommandLintsOnceForEveryReport(t *testing.T) {
	dir := t.TempDir()
	src := filepath.Join(dir, "a.go")
	if err := os.WriteFile(src, []byte("package p\n\nfunc fails() error { return nil }\n\nfunc F(n int) int {\n\tfails()\n\tn = n\n\treturn n\n}\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	raw, err := json.Marshal(unit.Config{ImportPath: "example.com/p", GoFiles: []string{src}, GOOS: "linux", GOARCH: "amd64"})
	if err != nil {
		t.Fatal(err)
	}
	cfg := filepath.Join(dir, "cfg.json")
	if err = os.WriteFile(cfg, raw, 0o644); err != nil {
		t.Fatal(err)
	}
	args := os.Args
	t.Cleanup(func() { os.Args = args })
	reports := map[string]string{}
	argv := []string{"/x/dx_go", "dx_golint"}
	for _, tool := range []string{"errcheck", "govet", "staticcheck"} {
		reports[tool] = filepath.Join(dir, tool+".json")
		argv = append(argv, "-"+tool, reports[tool])
	}
	var out, errOut bytes.Buffer
	if code := run(append(argv, cfg), &out, &errOut); code != 0 {
		t.Fatalf("code = %d, stderr = %s", code, errOut.String())
	}
	for tool, rule := range map[string]string{"errcheck": "errcheck", "govet": "assign", "staticcheck": "SA4018"} {
		raw, err = os.ReadFile(reports[tool])
		if err != nil {
			t.Fatal(err)
		}
		var report map[string]map[string][]json.RawMessage
		if err = json.Unmarshal(raw, &report); err != nil {
			t.Fatalf("%s report %s: %v", tool, raw, err)
		}
		if found := report["example.com/p"]; len(found) != 1 || len(found[rule]) != 1 {
			t.Errorf("%s: want one %s finding alone, got %s", tool, rule, raw)
		}
	}
}

func TestLintsForTheVersionOfTheModule(t *testing.T) {
	dir := t.TempDir()
	src, config := filepath.Join(dir, "a.go"), filepath.Join(dir, "govet.json")
	if err := os.WriteFile(src, []byte("package p\n\nfunc F(v interface{}) interface{} { return v }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(config, []byte(`{"any": {}}`), 0o644); err != nil {
		t.Fatal(err)
	}
	args := os.Args
	t.Cleanup(func() { os.Args = args })
	for version, want := range map[string]int{"go1.15": 0, "go1.18": 2} {
		raw, err := json.Marshal(unit.Config{ImportPath: "example.com/p", GoFiles: []string{src}, GOOS: "linux", GOARCH: "amd64", GoVersion: "go1.26", LintGoVersion: version})
		if err != nil {
			t.Fatal(err)
		}
		cfg, out := filepath.Join(dir, version+".json"), filepath.Join(dir, version+".report.json")
		if err = os.WriteFile(cfg, raw, 0o644); err != nil {
			t.Fatal(err)
		}
		var stdout, stderr bytes.Buffer
		if code := run([]string{"/x/dx_go", "dx_golint", "-govet", out, "-govet-config", config, cfg}, &stdout, &stderr); code != 0 {
			t.Fatalf("%s: code = %d, stderr = %s", version, code, stderr.String())
		}
		if raw, err = os.ReadFile(out); err != nil {
			t.Fatal(err)
		}
		var report map[string]map[string][]json.RawMessage
		if err = json.Unmarshal(raw, &report); err != nil {
			t.Fatalf("%s: report %s: %v", version, raw, err)
		}
		if got := len(report["example.com/p"]["any"]); got != want {
			t.Errorf("%s: %d findings of any, want %d: %s", version, got, want, raw)
		}
	}
}

func TestUnknownToolListsTheTools(t *testing.T) {
	var out, errOut bytes.Buffer
	if code := run([]string{"/x/dx_go"}, &out, &errOut); code != 2 {
		t.Fatalf("code = %d", code)
	}
	for name := range tools {
		if !strings.Contains(errOut.String(), name) {
			t.Errorf("stderr %q does not list %s", errOut.String(), name)
		}
	}
}
