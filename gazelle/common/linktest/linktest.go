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
	abs := filepath.Join(filepath.Dir(link), filepath.FromSlash(target))
	info, statErr := os.Stat(abs)
	if statErr != nil && !errors.Is(statErr, fs.ErrNotExist) {
		t.Fatal(statErr)
	}
	if statErr != nil || info.IsDir() {
		if out, err := exec.Command("cmd", "/c", "mklink", "/J", link, abs).CombinedOutput(); err != nil {
			t.Fatalf("mklink /J %s %s: %v: %s", link, abs, err, out)
		}
		return
	}
	if err := os.Link(abs, link); err != nil {
		t.Fatal(err)
	}
}
