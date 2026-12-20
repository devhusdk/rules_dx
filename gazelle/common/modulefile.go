package common

import (
	"os"
	"path"
	"path/filepath"
	"strings"
	"sync"

	"github.com/bazelbuild/buildtools/build"
)

type moduleData struct {
	text  string
	calls []*build.CallExpr
}

var modules sync.Map

func loadModule(repoRoot string) moduleData {
	if m, ok := modules.Load(repoRoot); ok {
		return m.(moduleData)
	}
	m, _ := modules.LoadOrStore(repoRoot, readModule(repoRoot))
	return m.(moduleData)
}

func moduleCalls(repoRoot string) []*build.CallExpr {
	return loadModule(repoRoot).calls
}

func ModuleText(repoRoot string) string {
	return loadModule(repoRoot).text
}

func readModule(repoRoot string) moduleData {
	var m moduleData
	seen := map[string]bool{}
	var walk func(rel string)
	walk = func(rel string) {
		if seen[rel] {
			return
		}
		seen[rel] = true
		data, err := os.ReadFile(filepath.Join(repoRoot, filepath.FromSlash(rel)))
		if err != nil {
			return
		}
		if rel == "MODULE.bazel" {
			m.text = string(data)
		}
		file, err := build.ParseModule(rel, data)
		if err != nil {
			return
		}
		for _, stmt := range file.Stmt {
			call, ok := stmt.(*build.CallExpr)
			if !ok {
				continue
			}
			if fn, ok := call.X.(*build.Ident); ok && fn.Name == "include" {
				if hasStarStar(call) {
					continue
				}
				if label, ok := includeLabel(call); ok {
					walk(repoRelative(label))
				}
				continue
			}
			m.calls = append(m.calls, call)
		}
	}
	walk("MODULE.bazel")
	return m
}

func includeLabel(call *build.CallExpr) (string, bool) {
	var label string
	var ok bool
	if len(call.List) == 1 {
		label, ok = stringValue(call.List[0])
	}
	if !ok {
		label, ok = stringArg(call, "label")
	}
	if !ok || !strings.HasPrefix(label, "//") || !strings.HasSuffix(label, ".MODULE.bazel") {
		return "", false
	}
	rel := repoRelative(label)
	if rel == ".." || strings.HasPrefix(rel, "../") || path.IsAbs(rel) {
		return "", false
	}
	return label, true
}
