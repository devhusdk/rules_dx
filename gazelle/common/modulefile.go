package common

import (
	"fmt"
	"path"
	"strings"
	"sync"

	"github.com/bazelbuild/buildtools/build"
)

type moduleData struct {
	text  string
	calls []*build.CallExpr
	tags  []ModuleTag
	errs  []error
}

type ModuleExtension struct {
	Module string
	File   string
	Name   string
}

type ModuleTag struct {
	Extension ModuleExtension
	Proxy     string
	Class     string
	File      string
	Line      int
	call      *build.CallExpr
	imports   map[string]string
	self      string
}

type TagString int

const (
	TagStringAbsent TagString = iota
	TagStringRead
	TagStringComputed
)

func (t ModuleTag) String(key string) (string, TagString) {
	for _, arg := range t.call.List {
		assign, ok := arg.(*build.AssignExpr)
		if !ok {
			continue
		}
		if lhs, lhsOK := assign.LHS.(*build.Ident); lhsOK && lhs.Name == key {
			if value, valueOK := stringValue(assign.RHS); valueOK {
				return value, TagStringRead
			}
			return "", TagStringComputed
		}
	}
	if hasStarStar(t.call) {
		return "", TagStringComputed
	}
	return "", TagStringAbsent
}

func (t ModuleTag) Imported(repo string) (string, bool) {
	apparent, ok := t.imports[repo]
	return apparent, ok
}

func (t ModuleTag) LocalFile(label string) (string, bool) {
	repo, pkg, name := splitLabel(label)
	return path.Join(pkg, name), repo == "" || repo == t.self
}

func (t ModuleTag) Position() string {
	return fmt.Sprintf("%s:%d", t.File, t.Line)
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

func ModuleTags(repoRoot string) []ModuleTag {
	return loadModule(repoRoot).tags
}

func ModuleText(repoRoot string) string {
	return loadModule(repoRoot).text
}

func readModule(repoRoot string) moduleData {
	var m moduleData
	var files []moduleSegment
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
		files = append(files, moduleSegment{rel, file})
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
	m.tags = readModuleTags(files, m.calls)
	return m
}

type moduleSegment struct {
	rel  string
	file *build.File
}

func moduleNames(calls []*build.CallExpr) (names map[string]string, self string) {
	names = map[string]string{}
	for _, call := range calls {
		fn, ok := call.X.(*build.Ident)
		if !ok || fn.Name != "module" && fn.Name != "bazel_dep" {
			continue
		}
		name, _ := stringArg(call, "name")
		apparent, renamed := stringArg(call, "repo_name")
		if !renamed || apparent == "" {
			apparent = name
		}
		names[apparent] = name
		if fn.Name == "module" {
			self = apparent
			names[""] = name
		}
	}
	return names, self
}

func readModuleTags(files []moduleSegment, calls []*build.CallExpr) []ModuleTag {
	names, self := moduleNames(calls)
	var tags []ModuleTag
	imports := map[ModuleExtension]map[string]string{}
	for _, segment := range files {
		proxies := map[string]ModuleExtension{}
		for _, stmt := range segment.file.Stmt {
			if assign, ok := stmt.(*build.AssignExpr); ok {
				lhs, lhsOK := assign.LHS.(*build.Ident)
				if extension, extensionOK := usedExtension(assign.RHS, names); lhsOK && extensionOK {
					proxies[lhs.Name] = extension
					if imports[extension] == nil {
						imports[extension] = map[string]string{}
					}
				}
				continue
			}
			call, ok := stmt.(*build.CallExpr)
			if !ok {
				continue
			}
			switch fn := call.X.(type) {
			case *build.Ident:
				if fn.Name != "use_repo" || len(call.List) == 0 {
					continue
				}
				if proxy, proxyOK := call.List[0].(*build.Ident); proxyOK {
					if extension, known := proxies[proxy.Name]; known {
						addImports(imports[extension], call.List[1:])
					}
				}
			case *build.DotExpr:
				proxy, proxyOK := fn.X.(*build.Ident)
				if !proxyOK {
					continue
				}
				extension, known := proxies[proxy.Name]
				if !known {
					continue
				}
				start, _ := call.Span()
				tags = append(tags, ModuleTag{
					Extension: extension,
					Proxy:     proxy.Name,
					Class:     fn.Name,
					File:      segment.rel,
					Line:      start.Line,
					call:      call,
					imports:   imports[extension],
					self:      self,
				})
			}
		}
	}
	return tags
}

func usedExtension(expr build.Expr, names map[string]string) (ModuleExtension, bool) {
	call, ok := expr.(*build.CallExpr)
	if !ok {
		return ModuleExtension{}, false
	}
	if fn, fnOK := call.X.(*build.Ident); !fnOK || fn.Name != "use_extension" {
		return ModuleExtension{}, false
	}
	arg := func(position int, key string) (string, bool) {
		if len(call.List) > position {
			if value, valueOK := stringValue(call.List[position]); valueOK {
				return value, true
			}
		}
		return stringArg(call, key)
	}
	file, fileOK := arg(0, "extension_bzl_file")
	name, nameOK := arg(1, "extension_name")
	if !fileOK || !nameOK {
		return ModuleExtension{}, false
	}
	repo, pkg, target := splitLabel(file)
	module, known := names[repo]
	if !known {
		module = repo
	}
	return ModuleExtension{Module: module, File: "//" + pkg + ":" + target, Name: name}, true
}

func addImports(imports map[string]string, args []build.Expr) {
	add := func(apparent, repo string) {
		if have, ok := imports[repo]; !ok || apparent == repo || have != repo && apparent < have {
			imports[repo] = apparent
		}
	}
	for _, arg := range args {
		switch arg := arg.(type) {
		case *build.StringExpr:
			add(arg.Value, arg.Value)
		case *build.AssignExpr:
			lhs, lhsOK := arg.LHS.(*build.Ident)
			if repo, ok := stringValue(arg.RHS); ok && lhsOK {
				add(lhs.Name, repo)
			}
		case *build.UnaryExpr:
			dict, ok := arg.X.(*build.DictExpr)
			if !ok {
				continue
			}
			for _, entry := range dict.List {
				apparent, apparentOK := stringValue(entry.Key)
				repo, repoOK := stringValue(entry.Value)
				if apparentOK && repoOK {
					add(apparent, repo)
				}
			}
		}
	}
}

func splitLabel(text string) (repo, pkg, name string) {
	rest := strings.TrimLeft(text, "@")
	if rest != text || strings.HasPrefix(text, "//") {
		repo, rest, _ = strings.Cut(rest, "//")
	} else {
		return "", "", strings.TrimPrefix(rest, ":")
	}
	pkg, name, ok := strings.Cut(rest, ":")
	if !ok {
		name = path.Base(pkg)
	}
	return repo, pkg, name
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
