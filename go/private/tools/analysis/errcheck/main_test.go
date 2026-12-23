package errcheck

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"testing"

	"github.com/devhusdk/rules_dx/go/private/tools/analysis/unit"
)

func TestMain(m *testing.M) {
	if os.Getenv(unit.ChildEnv) != "" {
		os.Exit(unit.Run("golint", []unit.Tool{Tool}, os.Args[1:], os.Stderr))
	}
	os.Exit(m.Run())
}

func TestToolReportsOnlyUncheckedErrors(t *testing.T) {
	cases := []struct {
		name     string
		source   string
		findings int
	}{
		{"nothing to report", "package main\n\nfunc fails() error { return nil }\n\nfunc main() {\n\tif err := fails(); err != nil {\n\t\tpanic(err)\n\t}\n}\n", 0},
		{"unchecked error", "package main\n\nfunc fails() error { return nil }\n\nfunc main() {\n\tfails()\n}\n", 1},
		{"blank error", "package main\n\nfunc fails() error { return nil }\n\nfunc main() {\n\t_ = fails()\n}\n", 1},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			src := filepath.Join(dir, "main.go")
			if err := os.WriteFile(src, []byte(tc.source), 0o644); err != nil {
				t.Fatal(err)
			}
			cfg, err := json.Marshal(unit.Config{ImportPath: "example.com/hello/main", GOOS: "linux", GOARCH: "amd64", GoFiles: []string{src}})
			if err != nil {
				t.Fatal(err)
			}
			cfgPath := filepath.Join(dir, "cfg.json")
			if err = os.WriteFile(cfgPath, cfg, 0o644); err != nil {
				t.Fatal(err)
			}
			reportPath := filepath.Join(dir, "report.json")
			var errOut bytes.Buffer
			if code := unit.Run("golint", []unit.Tool{Tool}, []string{"-errcheck", reportPath, cfgPath}, &errOut); code != 0 {
				t.Fatalf("exit %d: %s", code, errOut.String())
			}
			out, err := os.ReadFile(reportPath)
			if err != nil {
				t.Fatal(err)
			}
			var report map[string]map[string]json.RawMessage
			if err = json.Unmarshal(out, &report); err != nil {
				t.Fatalf("bad report %q: %v", out, err)
			}
			raw, found := report["example.com/hello/main"]["errcheck"]
			if tc.findings == 0 {
				if found {
					t.Fatalf("clean package reported %s", raw)
				}
				return
			}
			var diagnostics []json.RawMessage
			if err = json.Unmarshal(raw, &diagnostics); err != nil || len(diagnostics) != tc.findings {
				t.Fatalf("want %d diagnostics, got %s (%v)", tc.findings, raw, err)
			}
		})
	}
}
