//go:build !windows

package python

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestSettingsThatCannotBeFollowed(t *testing.T) {
	for _, tc := range []struct {
		name, settings, shut, want string
	}{
		{"unreadable settings", "DEBUG = True\n", "site/settings.py", "read pkg/site/settings.py"},
		{"unreadable base", "from .base import *\n", "site/base.py", "read pkg/site/base.py"},
		{"base above the top-level package", "from ...base import *\n", "", "pkg/site/settings.py: relative import"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg", map[string]string{
				"pkg/manage.py":        "import os\n\nif __name__ == \"__main__\":\n    os.environ.setdefault(\"DJANGO_SETTINGS_MODULE\", \"site.settings\")\n",
				"pkg/site/settings.py": tc.settings,
				"pkg/site/base.py":     "DEBUG = True\n",
			}, []string{"manage.py"})
			readable := false
			if tc.shut != "" {
				shut := filepath.Join(args.Dir, tc.shut)
				if err := os.Chmod(shut, 0); err != nil {
					t.Fatal(err)
				}
				if _, err := os.ReadFile(shut); err == nil {
					readable = true
				}
			}
			l := newLang()
			l.GenerateRules(args)
			if readable {
				if errs := l.Errors(); len(errs) != 0 {
					t.Errorf("errors = %v, want none for a user who can read every file", errs)
				}
				return
			}
			if errs := l.Errors(); len(errs) != 1 || !strings.Contains(errs[0], tc.want) {
				t.Errorf("errors = %v, want one that says %q", errs, tc.want)
			}
		})
	}
}
