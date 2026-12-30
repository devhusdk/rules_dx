package common

import (
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

func TestSharedTests(t *testing.T) {
	parse := func(content []byte) ParsedSource {
		defines, uses, _ := strings.Cut(string(content), "|")
		src := ParsedSource{Package: "p", Definitions: strings.Fields(defines)}
		for name := range strings.FieldsSeq(uses) {
			src.Imports = append(src.Imports, "p."+name)
		}
		return src
	}
	for name, tc := range map[string]struct {
		files map[string]string
		want  []string
	}{
		"class of the file name":        {map[string]string{"a/OneTest.x": "|", "b/TwoTest.x": "|OneTest"}, []string{"a/OneTest.x"}},
		"second class of a file":        {map[string]string{"OneTest.x": "Item|Item", "TwoTest.x": "|Item"}, []string{"OneTest.x"}},
		"class that two files define":   {map[string]string{"OneTest.x": "Item|", "TwoTest.x": "Item|", "Use.x": "|Item"}, []string{"OneTest.x", "TwoTest.x"}},
		"class that only its file uses": {map[string]string{"OneTest.x": "Item|Item", "TwoTest.x": "|Other"}, nil},
	} {
		t.Run(name, func(t *testing.T) {
			dir := t.TempDir()
			for file, content := range tc.files {
				if err := os.MkdirAll(filepath.Join(dir, filepath.Dir(file)), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(filepath.Join(dir, file), []byte(content), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			s := &sourceCircles{names: TestNames{Suffixes: []string{"Test"}}, candidates: JVMCandidates, parse: parse}
			got := s.sharedTests(dir, slices.Sorted(maps.Keys(tc.files)), []string{".x"}, func(string) bool { return false })
			if files := slices.Sorted(maps.Keys(got)); !slices.Equal(files, tc.want) {
				t.Errorf("sharedTests() = %v, want %v", files, tc.want)
			}
		})
	}
}
