package cc

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var sourceRoots = common.NewSourceRoots(slices.Concat(SupportedSrcExts, SupportedHdrExts), nil, isHeaderRoot, folderNeeds)

func isHeaderRoot(_ *config.Config, rel string) bool {
	parent := path.Dir(rel)
	return rel != "" && (parent == "." || path.Base(parent) == includeDir)
}

func folderNeeds(dir string, files []string) map[string]map[string]bool {
	contents := make(map[string]lexed, len(files))
	for _, name := range files {
		if !isPlaced(name) || IsTestSource(name) {
			continue
		}
		content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil {
			continue
		}
		if parsed := lex(content); !parsed.main {
			contents[name] = parsed
		}
	}
	folders := make(map[string]string)
	root := filepath.ToSlash(dir)
	for name := range contents {
		if !isCudaLibraryHeader(name) {
			continue
		}
		full := path.Join(root, name)
		for at := strings.LastIndexByte(full, '/'); at >= 0; at = strings.LastIndexByte(full[:at], '/') {
			folders[full[at+1:]] = path.Dir(name)
		}
	}
	needs := make(map[string]map[string]bool)
	for name, parsed := range contents {
		from := path.Dir(name)
		if needs[from] == nil {
			needs[from] = make(map[string]bool)
		}
		for _, include := range slices.Concat(parsed.quoted, parsed.systemPaths()) {
			to, ok := folders[path.Join(root, from, include)[1:]]
			if !ok {
				to, ok = folders[include]
			}
			if ok && to != from {
				needs[from][to] = true
			}
		}
	}
	return needs
}
