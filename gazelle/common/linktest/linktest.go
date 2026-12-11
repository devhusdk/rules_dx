// Package linktest creates directory and file links for tests on every OS.
package linktest

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"testing"
)

// Link makes link refer to target, which is relative to link's directory as with os.Symlink.
// Where unprivileged symlinks are unavailable (Windows) it uses a directory junction or a
// hard link, both of which the standard library follows transparently.
func Link(t testing.TB, target, link string) {
	t.Helper()
	err := os.Symlink(target, link)
	if err == nil {
		return
	}
	if runtime.GOOS != "windows" {
		t.Fatal(err)
	}
	abs := filepath.Join(filepath.Dir(link), filepath.FromSlash(target))
	info, statErr := os.Stat(abs)
	if statErr != nil {
		t.Fatal(statErr)
	}
	if info.IsDir() {
		if out, err := exec.Command("cmd", "/c", "mklink", "/J", link, abs).CombinedOutput(); err != nil {
			t.Fatalf("mklink /J %s %s: %v: %s", link, abs, err, out)
		}
		return
	}
	if err := os.Link(abs, link); err != nil {
		t.Fatal(err)
	}
}
