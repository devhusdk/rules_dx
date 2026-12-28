package common

import (
	"fmt"
	"path"
	"slices"
	"strings"
	"sync"

	"github.com/bazelbuild/buildtools/build"
)

type moduleData struct {
	text   string
	calls  []*build.CallExpr
	tags   []ModuleTag
	unread []unreadUse
	errs   []error
}

type unreadUse struct {
	extension ModuleExtension
	problem   string
}

type ModuleExtension struct {
	Module   string
	File     string
	Name     string
	Isolated string
	Unread   string
}

type ModuleTag struct {
	Extension ModuleExtension
	Proxy     string
	Class     string
	File      string
	Line      int
	call      *build.CallExpr
	imports   *repoImports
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

func (t ModuleTag) Strings(key string) []string {
	var values []string
	for _, arg := range t.call.List {
		assign, ok := arg.(*build.AssignExpr)
		if !ok {
			continue
		}
		lhs, lhsOK := assign.LHS.(*build.Ident)
		list, listOK := assign.RHS.(*build.ListExpr)
		if !lhsOK || !listOK || lhs.Name != key {
			continue
		}
		for _, item := range list.List {
			if value, read := stringValue(item); read {
				values = append(values, value)
			}
		}
	}
	return values
}

func (t ModuleTag) isFalse(key string) bool {
	return slices.ContainsFunc(t.call.List, func(arg build.Expr) bool {
		assign, ok := arg.(*build.AssignExpr)
		if !ok {
			return false
		}
		name, named := assign.LHS.(*build.Ident)
		value, plain := assign.RHS.(*build.Ident)
		return named && plain && name.Name == key && value.Name == "False"
	})
}

func (t ModuleTag) Imported(repo string) (string, bool) {
	apparent, ok := t.imports.names[repo]
	return apparent, ok
}

func (t ModuleTag) unreadImport(repo string) string {
	if t.imports.unread == "" {
		return ""
	}
	return fmt.Sprintf("@%s provides it, but the use_repo at %s has names that are not string literals; write the strings there", repo, t.imports.unread)
}

func (t ModuleTag) LocalFile(label string) (string, bool) {
	repo, pkg, name := splitLabel(label)
	return path.Join(pkg, name), repo == "" || repo == t.self
}

func (t ModuleTag) localLabels() []string {
	var labels []string
	for _, arg := range t.call.List {
		if assign, ok := arg.(*build.AssignExpr); ok {
			if value, read := stringValue(assign.RHS); read && strings.Contains(value, "//") {
				if _, local := t.LocalFile(value); local {
					labels = append(labels, value)
				}
			}
		}
	}
	return labels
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
	m.tags, m.unread = readModuleTags(files, m.calls)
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

type tagReader struct {
	names   map[string]string
	self    string
	rel     string
	proxies map[string]ModuleExtension
	imports map[ModuleExtension]*repoImports
	tags    []ModuleTag
	unread  []unreadUse
}

func readModuleTags(files []moduleSegment, calls []*build.CallExpr) ([]ModuleTag, []unreadUse) {
	names, self := moduleNames(calls)
	r := &tagReader{names: names, self: self, imports: map[ModuleExtension]*repoImports{}}
	for _, segment := range files {
		r.rel = segment.rel
		r.proxies = map[string]ModuleExtension{}
		for _, stmt := range segment.file.Stmt {
			r.statement(stmt)
		}
	}
	return r.tags, r.unread
}

func (r *tagReader) statement(stmt build.Expr) {
	assign, ok := stmt.(*build.AssignExpr)
	if !ok {
		r.visit(stmt)
		return
	}
	lhs, named := assign.LHS.(*build.Ident)
	if !named {
		r.visit(assign.RHS)
		return
	}
	extension, known := r.proxy(assign.RHS)
	if !known {
		extension, known = r.usedExtension(assign.RHS)
	}
	if known {
		r.proxies[lhs.Name] = extension
		if r.imports[extension] == nil {
			r.imports[extension] = &repoImports{names: map[string]string{}}
		}
		return
	}
	r.visit(assign.RHS)
	delete(r.proxies, lhs.Name)
}

func (r *tagReader) visit(expr build.Expr) {
	switch expr := expr.(type) {
	case *build.Ident:
		if extension, known := r.proxies[expr.Name]; known {
			r.unreadable(expr, extension, expr.Name)
		}
		return
	case *build.AssignExpr:
		r.visit(expr.RHS)
		return
	case *build.CallExpr:
		if r.call(expr) {
			return
		}
	}
	build.WalkOnce(expr, func(child *build.Expr) { r.visit(*child) })
}

func (r *tagReader) call(call *build.CallExpr) bool {
	args := call.List
	switch fn := call.X.(type) {
	case *build.Ident:
		if fn.Name == "use_extension" {
			extension, _ := r.usedExtension(call)
			r.unreadable(call, extension, "<name>")
			return true
		}
		if len(args) == 0 || !slices.Contains([]string{"use_repo", "inject_repo", "override_repo"}, fn.Name) {
			return false
		}
		extension, known := r.proxy(args[0])
		if !known {
			return false
		}
		args = args[1:]
		if fn.Name == "use_repo" {
			r.imports[extension].add(args, r.position(call))
		}
	case *build.DotExpr:
		extension, known := r.proxy(fn.X)
		if !known {
			return false
		}
		start, _ := call.Span()
		r.tags = append(r.tags, ModuleTag{
			Extension: extension,
			Proxy:     MustAs[*build.Ident](fn.X).Name,
			Class:     fn.Name,
			File:      r.rel,
			Line:      start.Line,
			call:      call,
			imports:   r.imports[extension],
			self:      r.self,
		})
	default:
		return false
	}
	for _, arg := range args {
		r.visit(arg)
	}
	return true
}

func (r *tagReader) proxy(expr build.Expr) (ModuleExtension, bool) {
	ident, ok := expr.(*build.Ident)
	if !ok {
		return ModuleExtension{}, false
	}
	extension, known := r.proxies[ident.Name]
	return extension, known
}

func (r *tagReader) position(expr build.Expr) string {
	start, _ := expr.Span()
	return fmt.Sprintf("%s:%d", r.rel, start.Line)
}

func (r *tagReader) unreadable(expr build.Expr, extension ModuleExtension, name string) {
	used := name
	if _, call := expr.(*build.CallExpr); call {
		used = "use_extension"
	}
	r.unread = append(r.unread, unreadUse{extension, fmt.Sprintf("%s: cannot read this use of %s; write its tags as %s.<tag>(...)", r.position(expr), used, name)})
}

func (r *tagReader) usedExtension(expr build.Expr) (ModuleExtension, bool) {
	call, ok := expr.(*build.CallExpr)
	if !ok {
		return ModuleExtension{}, false
	}
	if fn, fnOK := call.X.(*build.Ident); !fnOK || fn.Name != "use_extension" {
		return ModuleExtension{}, false
	}
	unread := func(key, want, write string) (ModuleExtension, bool) {
		return ModuleExtension{Unread: fmt.Sprintf("%s: cannot read %s of use_extension, which is not %s; write the %s there", r.position(call), key, want, write)}, true
	}
	var values [2]string
	for i, key := range []string{"extension_bzl_file", "extension_name"} {
		value, read := stringArg(call, key)
		if len(call.List) > i {
			if positional, positionalOK := stringValue(call.List[i]); positionalOK {
				value, read = positional, true
			}
		}
		if !read {
			return unread(key, "a string literal", "string")
		}
		values[i] = value
	}
	repo, pkg, target := splitLabel(values[0])
	module, known := r.names[repo]
	if !known {
		module = repo
	}
	extension := ModuleExtension{Module: module, File: "//" + pkg + ":" + target, Name: values[1]}
	for _, arg := range call.List {
		assign, assignOK := arg.(*build.AssignExpr)
		if !assignOK {
			continue
		}
		if lhs, lhsOK := assign.LHS.(*build.Ident); !lhsOK || lhs.Name != "isolate" {
			continue
		}
		value, valueOK := assign.RHS.(*build.Ident)
		switch {
		case valueOK && value.Name == "True":
			extension.Isolated = r.position(call)
		case !valueOK || value.Name != "False":
			return unread("isolate", "True or False", "value")
		}
	}
	return extension, true
}

type repoImports struct {
	names  map[string]string
	unread string
}

func (i *repoImports) add(args []build.Expr, position string) {
	add := func(apparent, repo string) {
		if have, ok := i.names[repo]; !ok || apparent == repo || have != repo && apparent < have {
			i.names[repo] = apparent
		}
	}
	for _, arg := range args {
		switch arg := arg.(type) {
		case *build.StringExpr:
			add(arg.Value, arg.Value)
			continue
		case *build.AssignExpr:
			lhs, lhsOK := arg.LHS.(*build.Ident)
			if repo, ok := stringValue(arg.RHS); ok && lhsOK {
				add(lhs.Name, repo)
				continue
			}
		case *build.UnaryExpr:
			if dict, ok := arg.X.(*build.DictExpr); ok {
				for _, entry := range dict.List {
					apparent, apparentOK := stringValue(entry.Key)
					repo, repoOK := stringValue(entry.Value)
					if apparentOK && repoOK {
						add(apparent, repo)
					} else {
						i.unread = position
					}
				}
				continue
			}
		}
		i.unread = position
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
