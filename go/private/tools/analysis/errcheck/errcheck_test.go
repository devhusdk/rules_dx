package errcheck

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/kisielk/errcheck/errcheck"
)

func flagValue(name string) string {
	return errcheck.Analyzer.Flags.Lookup(name).Value.String()
}

func TestTurnsBlankAndAssertOn(t *testing.T) {
	if err := configure(nil); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"blank", "assert"} {
		if got := flagValue(name); got != "true" {
			t.Errorf("%s = %s", name, got)
		}
	}
}

func TestExcludeFile(t *testing.T) {
	path := filepath.Join(t.TempDir(), "exclude.txt")
	if err := os.WriteFile(path, []byte("os.Remove\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := configure([]string{"-exclude=" + path}); err != nil {
		t.Fatal(err)
	}
	if got := flagValue("exclude"); got != path {
		t.Errorf("exclude = %s", got)
	}
}
