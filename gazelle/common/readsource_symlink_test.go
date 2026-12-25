//go:build !windows

package common

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"syscall"
	"testing"
)

func offerPipe(t *testing.T, name, content string) {
	t.Helper()
	if err := syscall.Mkfifo(name, 0o600); err != nil {
		t.Fatal(err)
	}
	written := make(chan error, 1)
	go func() { written <- os.WriteFile(name, []byte(content), 0) }()
	t.Cleanup(func() {
		reader, err := os.OpenFile(name, os.O_RDONLY|syscall.O_NONBLOCK, 0)
		if err != nil {
			t.Fatal(err)
		}
		if writeErr := <-written; writeErr != nil {
			t.Logf("write %s: %v", name, writeErr)
		}
		if closeErr := reader.Close(); closeErr != nil {
			t.Error(closeErr)
		}
	})
}

func TestReadSourceReadsOnlyRegularFiles(t *testing.T) {
	for _, tc := range []struct {
		name, file string
		want       error
	}{
		{"file", "source", nil},
		{"link to a file", "source-link", nil},
		{"pipe", "pipe", ErrNotRegular},
		{"link to a pipe", "pipe-link", ErrNotRegular},
		{"link to a device", "device-link", ErrNotRegular},
		{"directory", "directory", ErrNotRegular},
		{"missing", "missing", fs.ErrNotExist},
		{"dangling link", "missing-link", fs.ErrNotExist},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			if err := os.WriteFile(filepath.Join(dir, "source"), []byte("\ufeffcontent"), 0o600); err != nil {
				t.Fatal(err)
			}
			if err := os.Mkdir(filepath.Join(dir, "directory"), 0o700); err != nil {
				t.Fatal(err)
			}
			offerPipe(t, filepath.Join(dir, "pipe"), "content")
			for link, target := range map[string]string{"source-link": "source", "pipe-link": "pipe", "device-link": os.DevNull, "missing-link": "missing"} {
				if err := os.Symlink(target, filepath.Join(dir, link)); err != nil {
					t.Fatal(err)
				}
			}
			content, err := ReadSource(filepath.Join(dir, tc.file))
			if !errors.Is(err, tc.want) {
				t.Fatalf("error = %v, want %v", err, tc.want)
			}
			if tc.want == nil && string(content) != "content" {
				t.Errorf("content = %q, want %q", content, "content")
			}
		})
	}
}
