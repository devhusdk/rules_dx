package common

import (
	"maps"
	"os"
	"path/filepath"
	"testing"
)

func TestSharedTests(t *testing.T) {
	dir := t.TempDir()
	for name, content := range map[string]string{"a/OneTest.x": "p", "b/TwoTest.x": "OneTest"} {
		if err := os.MkdirAll(filepath.Join(dir, filepath.Dir(name)), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, name), []byte(content), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	s := &sourceCircles{names: TestNames{Suffixes: []string{"Test"}}, candidates: JVMCandidates, parse: func(content []byte) ParsedSource {
		return ParsedSource{Package: "p", Imports: []string{"p." + string(content)}}
	}}
	got := s.sharedTests(dir, []string{"a/OneTest.x", "b/TwoTest.x"}, []string{".x"})
	if want := map[string]bool{"a/OneTest.x": true}; !maps.Equal(got, want) {
		t.Errorf("sharedTests() = %v, want %v", got, want)
	}
}
