//go:build !windows

package ansible

import (
	"os"
	"path/filepath"
	"testing"
)

func TestUnreadableFilesAreReported(t *testing.T) {
	t.Run("a playbook that no library lists", func(t *testing.T) {
		link := func(dir string) error { return os.Symlink("site.yml", filepath.Join(dir, "site.yml")) }
		wantRefusal(t, "", nil, link, "read site.yml: ")
	})
	t.Run("a template", func(t *testing.T) {
		if os.Geteuid() == 0 {
			t.Skip("root reads every file")
		}
		lock := func(dir string) error { return os.Chmod(filepath.Join(dir, "templates", "a.j2"), 0) }
		wantRefusal(t, "", files{"site.yml": play("    - ping:\n"), "templates/a.j2": ""}, lock, "read templates/a.j2: ")
	})
}
