package main

import (
	"archive/zip"
	"bytes"
	"os"
	"path/filepath"
	"testing"
)

func writeJar(t *testing.T, name string, entries map[string]string) string {
	t.Helper()
	var buffer bytes.Buffer
	archive := zip.NewWriter(&buffer)
	for entry, text := range entries {
		w, err := archive.Create(entry)
		must(t, err)
		_, err = w.Write([]byte(text))
		must(t, err)
	}
	must(t, archive.Close())
	path := filepath.Join(t.TempDir(), name)
	must(t, os.WriteFile(path, buffer.Bytes(), 0o600))
	return path
}

func must(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func TestRunWritesSortedNames(t *testing.T) {
	classes := writeJar(t, "lib.jar", map[string]string{
		"b/Thing.class":         "",
		"a/pkg$inner$.class":    "",
		"META-INF/v/skip.class": "",
		"TopLevel.class":        "",
		"b/readme.txt":          "",
	})
	sources := writeJar(t, "lib-sources.jar", map[string]string{"X.kt": "@file:JvmName(\"X\")\npackage c.d\n"})
	for _, test := range []struct {
		mode   string
		inputs []string
		want   string
	}{
		{"packages", []string{classes, sources}, "a\na.pkg\na.pkg.inner\nb\nc.d\n"},
		{"beams", []string{"x/ebin/Elixir.Kernel.beam", "y/ebin/Elixir.Access.beam", "z/ebin/Elixir.Kernel.beam"}, "Access\nKernel\n"},
	} {
		out := filepath.Join(t.TempDir(), "out.txt")
		must(t, run(append([]string{test.mode, out}, test.inputs...)))
		got, err := os.ReadFile(out)
		must(t, err)
		if string(got) != test.want {
			t.Errorf("%s = %q, want %q", test.mode, got, test.want)
		}
	}
}
