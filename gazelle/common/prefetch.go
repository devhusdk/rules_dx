package common

import (
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
)

type parseAhead struct {
	parse   func(content []byte) ParsedSource
	exts    []string
	values  sync.Map
	started sync.Map
}

func (p *parseAhead) get(content []byte) ParsedSource {
	value, _ := p.values.LoadOrStore(string(content), sync.OnceValue(func() ParsedSource { return p.parse(content) }))
	return MustAs[func() ParsedSource](value)()
}

func (p *parseAhead) start(repoRoot string) {
	if _, started := p.started.LoadOrStore(repoRoot, true); started {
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
			if d.Type().IsRegular() && HasExt(name, p.exts) {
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
				if content, err := os.ReadFile(name); err == nil {
					p.get(content)
				}
			}
		}()
	}
}
