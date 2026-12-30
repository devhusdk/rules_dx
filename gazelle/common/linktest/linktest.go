package linktest

import (
	"errors"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"testing"
)

func Link(t testing.TB, target, link string) {
	t.Helper()
	err := os.Symlink(target, link)
	if err == nil {
		return
	}
	if runtime.GOOS != "windows" {
		t.Fatal(err)
	}
	abs := filepath.FromSlash(target)
	if !filepath.IsAbs(abs) {
		abs = filepath.Join(filepath.Dir(link), abs)
	}
	info, statErr := os.Stat(abs)
	if statErr != nil && !errors.Is(statErr, fs.ErrNotExist) {
		t.Fatal(statErr)
	}
	if statErr != nil || info.IsDir() {
		if out, combinedErr := exec.CommandContext(t.Context(), "cmd", "/c", "mklink", "/J", link, abs).CombinedOutput(); combinedErr != nil {
			t.Fatalf("mklink /J %s %s: %v: %s", link, abs, combinedErr, out)
		}
		return
	}
	if linkErr := os.Link(abs, link); linkErr != nil {
		t.Fatal(linkErr)
	}
}
