// Package treetest writes file trees for gazelle language tests.
package treetest

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// Write creates files under dir and returns the names that sit directly in dir.
func Write(t *testing.T, dir string, files map[string]string) []string {
	t.Helper()
	var regular []string
	for name, content := range files {
		p := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
		if !strings.Contains(name, "/") {
			regular = append(regular, name)
		}
	}
	return regular
}
