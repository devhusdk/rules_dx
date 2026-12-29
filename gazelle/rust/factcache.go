package rust

import (
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

type factKey struct {
	path    string
	content string
}

var factCache sync.Map

func cachedFacts(path string, content []byte) (*FileFacts, error) {
	parse, _ := factCache.LoadOrStore(factKey{path, string(content)}, sync.OnceValues(func() (*FileFacts, error) {
		return ParseFacts(path, content)
	}))
	return common.MustAs[func() (*FileFacts, error)](parse)()
}

var prefetched sync.Map

func prefetchFacts(repoRoot string) {
	if _, started := prefetched.LoadOrStore(repoRoot, true); started {
		return
	}
	files := make(chan string, 4096)
	go func() {
		defer close(files)
		walked := filepath.WalkDir(repoRoot, func(name string, d fs.DirEntry, err error) error {
			if err != nil {
				return nil
			}
			if d.IsDir() && name != repoRoot && (strings.HasPrefix(d.Name(), ".") || d.Name() == "node_modules" || d.Name() == "target") {
				return fs.SkipDir
			}
			if d.Type().IsRegular() && strings.HasSuffix(name, ".rs") {
				files <- name
			}
			return nil
		})
		if walked != nil {
			return
		}
	}()
	for range max(1, runtime.GOMAXPROCS(0)-1) {
		go func() {
			for name := range files {
				content, err := os.ReadFile(name)
				if err != nil {
					continue
				}
				rel, err := filepath.Rel(repoRoot, name)
				if err != nil {
					continue
				}
				if _, parseErr := cachedFacts(filepath.ToSlash(rel), content); parseErr != nil {
					continue
				}
			}
		}()
	}
}
