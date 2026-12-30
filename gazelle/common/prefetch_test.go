package common

import (
	"os"
	"path/filepath"
	"testing"
)

func TestParseAheadParsesAFileBeforeItIsAskedForAndOnlyOnce(t *testing.T) {
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "A.java"), []byte("class A {}"), 0o600); err != nil {
		t.Fatal(err)
	}
	parsed := make(chan string, 2)
	ahead := &parseAhead{exts: []string{".java"}, parse: func(content []byte) ParsedSource {
		parsed <- string(content)
		return ParsedSource{Package: "p"}
	}}
	ahead.start(root)
	if got := <-parsed; got != "class A {}" {
		t.Fatalf("parsed %q", got)
	}
	if got := ahead.get([]byte("class A {}")); got.Package != "p" {
		t.Fatalf("got %+v", got)
	}
	if len(parsed) != 0 {
		t.Fatalf("parsed again: %q", <-parsed)
	}
}
