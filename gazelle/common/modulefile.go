package common

import (
	"path"
	"strings"
	"sync"

	"github.com/bazelbuild/buildtools/build"
)

type moduleData struct {
	text  string
	calls []*build.CallExpr
	errs  []error
}

var modules sync.Map

func loadModule(repoRoot string) moduleData {
	loaded, ok := modules.Load(repoRoot)
	if !ok {
		loaded, _ = modules.LoadOrStore(repoRoot, readModule(repoRoot))
	}
	m := MustAs[moduleData](loaded)
	for _, err := range m.errs {
		Errors.Add(GenerationError{Language: "module", Package: InPackage(""), Message: "module: " + err.Error()})
	}
	return m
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
		file := &build.File{}
		err := ReadManifest(repoRoot, rel, func(content []byte) (err error) {
			if rel == "MODULE.bazel" {
				m.text = string(content)
			}
			file, err = build.ParseModule(rel, content)
			return err
		})
		if err != nil {
			m.errs = append(m.errs, err)
			return
		}
		for _, stmt := range file.Stmt {
			call, ok := stmt.(*build.CallExpr)
			if !ok {
				continue
			}
			if fn, fnOK := call.X.(*build.Ident); fnOK && fn.Name == "include" {
				if hasStarStar(call) {
					continue
				}
				if label, labelOK := includeLabel(call); labelOK {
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
