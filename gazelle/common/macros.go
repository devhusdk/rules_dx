package common

import (
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	anyName       = ".*"
	maxMacroDepth = 20
)

var (
	pureFunctions = []string{
		"Label", "abs", "all", "any", "bool", "depset", "dict", "dir", "enumerate", "fail", "float", "getattr", "glob", "hasattr", "hash", "int", "len", "list", "max", "min",
		"package_name", "package_relative_label", "print", "range", "repository_name", "repr", "reversed", "select", "set", "sorted", "str", "struct", "tuple", "type", "zip",
	}
	pureMethods = []string{
		"append", "capitalize", "clear", "count", "difference", "elems", "endswith", "extend", "find", "format", "get", "index", "insert", "intersection", "isalnum", "isalpha",
		"isdigit", "islower", "isspace", "istitle", "isupper", "items", "join", "keys", "lower", "lstrip", "partition", "pop", "popitem", "remove", "removeprefix", "removesuffix",
		"replace", "rfind", "rindex", "rpartition", "rsplit", "rstrip", "setdefault", "split", "splitlines", "startswith", "strip", "title", "union", "update", "upper", "values",
	}
	percentVerb = regexp.MustCompile(`%(\(\w+\))?[a-zA-Z%]`)
	formatField = regexp.MustCompile(`\{[^{}]*\}`)
)

type starlarkFile struct {
	pkg     string
	name    string
	stmts   []build.Expr
	loads   map[string]loadedSymbol
	defs    map[string]*build.DefStmt
	assigns map[string]build.Expr
}

type loadedSymbol struct {
	from label.Label
	name string
}

func (f *starlarkFile) followWorkspaces(c *config.Config) {
	for name, symbol := range f.loads {
		symbol.from = macroFile(c, f.pkg, symbol.from.String())
		f.loads[name] = symbol
	}
}

func newStarlarkFile(pkg string, file *build.File) *starlarkFile {
	f := &starlarkFile{pkg: pkg, stmts: file.Stmt, loads: map[string]loadedSymbol{}, defs: map[string]*build.DefStmt{}, assigns: map[string]build.Expr{}}
	for _, stmt := range file.Stmt {
		switch s := stmt.(type) {
		case *build.LoadStmt:
			from, err := label.Parse(s.Module.Value)
			if err != nil {
				continue
			}
			for i, to := range s.To {
				f.loads[to.Name] = loadedSymbol{from.Abs("", pkg), s.From[i].Name}
			}
		case *build.DefStmt:
			f.defs[s.Name] = s
		case *build.AssignExpr:
			if name, ok := s.LHS.(*build.Ident); ok {
				f.assigns[name.Name] = s.RHS
			}
		}
	}
	return f
}

type starlarkReader struct {
	args   language.GenerateArgs
	kinds  map[string]rule.KindInfo
	mapped bool
}

type macroOutputs struct {
	starlarkReader
	patterns []string
}

func (m *macroOutputs) mayWrite(name string) bool {
	return slices.ContainsFunc(m.patterns, func(pattern string) bool {
		return pattern == anyName || regexp.MustCompile(`(?s)^(?:`+pattern+`)$`).MatchString(name)
	})
}

func (m *macroOutputs) hasUnknown() bool { return slices.Contains(m.patterns, anyName) }

func (m *macroOutputs) namesByPattern(name string) bool {
	named := &macroOutputs{patterns: slices.DeleteFunc(slices.Clone(m.patterns), func(pattern string) bool { return pattern == anyName })}
	return named.mayWrite(name)
}

func (m starlarkReader) external(from label.Label) bool {
	return from.Repo != "" && from.Repo != "@" && from.Repo != m.args.Config.RepoName
}

func (m starlarkReader) cacheKind(kind string) string {
	if m.mapped {
		return kind + " of mapped macros"
	}
	return kind
}

func (m starlarkReader) load(from label.Label) *starlarkFile {
	rel := path.Join(from.Pkg, from.Name)
	return Cached(m.args.Config, m.cacheKind("starlark"), rel, func() *starlarkFile {
		content, err := ReadOptional(absPath(m.args.Config, rel))
		if err != nil {
			ReportUnread("starlark", from.Pkg, from.Name, err)
		}
		if content == nil {
			return nil
		}
		file, err := build.ParseBzl(rel, content)
		if err != nil {
			if m.mapped {
				ReportUnread("starlark", from.Pkg, from.Name, err)
			}
			return nil
		}
		loaded := newStarlarkFile(from.Pkg, file)
		loaded.name = from.Name
		if m.mapped {
			loaded.followWorkspaces(m.args.Config)
		}
		return loaded
	})
}

func (m *macroOutputs) statement(stmt build.Expr, in *starlarkFile) {
	m.body(&build.DefStmt{Body: []build.Expr{stmt}}, make(map[string]string), in, 0)
}

func (m starlarkReader) languageKind(kind string) bool {
	known := func(kind string) bool {
		_, own := m.kinds[kind]
		_, registered := registeredKinds()[kind]
		return own || registered
	}
	if known(kind) || m.args.Config == nil {
		return known(kind)
	}
	for from := range m.args.Config.KindMap {
		if known(from) && mappedKind(m.args.Config.KindMap, from) == kind {
			return true
		}
	}
	return false
}

func (m *macroOutputs) call(call *build.CallExpr, in *starlarkFile, env map[string]string, depth int) {
	if slices.Contains(m.patterns, anyName) {
		return
	}
	kind, trusted := "", depth == 0
	switch fn := call.X.(type) {
	case *build.Ident:
		if _, bound := env[fn.Name]; bound {
			m.patterns = append(m.patterns, anyName)
			return
		}
		if _, loaded := in.loads[fn.Name]; !loaded && in.defs[fn.Name] == nil && slices.Contains(pureFunctions, fn.Name) {
			return
		}
		kind = fn.Name
	case *build.DotExpr:
		if x, ok := fn.X.(*build.Ident); !ok || x.Name != "native" {
			if !slices.Contains(pureMethods, fn.Name) {
				m.patterns = append(m.patterns, anyName)
			}
			return
		}
		if slices.Contains(pureFunctions, fn.Name) {
			return
		}
		kind, trusted, in = fn.Name, true, &starlarkFile{}
	default:
		m.patterns = append(m.patterns, anyName)
		return
	}
	declared, named, forwarded := false, "", false
	for _, arg := range call.List {
		if key, value := keyword(arg); key == "out" || key == "outs" {
			declared = true
			m.patterns = append(m.patterns, listPatterns(value, env)...)
		} else if key == "name" {
			named = namePattern(value, env)
		}
		if star, ok := arg.(*build.UnaryExpr); ok && star.Op == "**" {
			forwarded = true
		}
	}
	if named == "" && forwarded {
		named = anyName
	}
	if named != "" {
		m.patterns = append(m.patterns, named)
	}
	if m.languageKind(kind) {
		if trusted {
			return
		}
		trusted = true
	}
	trusted = trusted && (declared || m.languageKind(kind) || declaresOutputs(kind))
	if !m.expand(call, kind, named, forwarded, in, env, depth) && !trusted {
		m.patterns = append(m.patterns, anyName)
	}
}

func (m *macroOutputs) expand(call *build.CallExpr, kind, named string, forwarded bool, in *starlarkFile, env map[string]string, depth int) bool {
	for loaded := false; in != nil && depth < maxMacroDepth; depth++ {
		if def := in.defs[kind]; def != nil {
			m.body(def, bind(def, call, env), in, depth+1)
			return true
		}
		if value, assigned := in.assigns[kind]; assigned {
			made := As[*build.CallExpr](value)
			switch {
			case in.builtin(made, "rule") && !hasOutputAttrs(made, forwarded):
			case in.builtin(made, "macro") && named != "":
				m.patterns = append(m.patterns, named+anyName)
			default:
				m.patterns = append(m.patterns, anyName)
			}
			return true
		}
		symbol, ok := in.loads[kind]
		if !ok && !loaded || ok && m.external(symbol.from) {
			return false
		}
		if !ok {
			break
		}
		in, kind, loaded = m.load(symbol.from), symbol.name, true
	}
	m.patterns = append(m.patterns, anyName)
	return true
}

func (f *starlarkFile) builtin(call *build.CallExpr, name string) bool {
	if call == nil {
		return false
	}
	fn, ok := call.X.(*build.Ident)
	_, loaded := f.loads[name]
	return ok && fn.Name == name && !loaded && f.defs[name] == nil
}

func (m *macroOutputs) body(def *build.DefStmt, env map[string]string, in *starlarkFile, depth int) {
	assigned := make(map[string]int)
	walkBody(def, func(e, parent build.Expr) {
		switch s := e.(type) {
		case *build.AssignExpr:
			if _, argument := parent.(*build.CallExpr); !argument {
				for _, name := range idents(s.LHS) {
					assigned[name]++
				}
			}
		case *build.ForStmt:
			for _, name := range idents(s.Vars) {
				assigned[name] += 2
			}
		case *build.ForClause:
			for _, name := range idents(s.Vars) {
				assigned[name] += 2
			}
		case *build.DefStmt:
			assigned[s.Name] += 2
			for _, name := range parameters(s) {
				assigned[name] += 2
			}
		case *build.LambdaExpr:
			for _, param := range s.Function.Params {
				for _, name := range idents(param) {
					assigned[name] += 2
				}
			}
		}
	})
	for name := range assigned {
		if _, parameter := env[name]; parameter {
			assigned[name]++
		}
		env[name] = anyName
	}
	walkBody(def, func(e, parent build.Expr) {
		switch s := e.(type) {
		case *build.AssignExpr:
			name, single := s.LHS.(*build.Ident)
			if _, argument := parent.(*build.CallExpr); !argument && single && s.Op == "=" && assigned[name.Name] == 1 {
				env[name.Name] = namePattern(s.RHS, env)
			}
		case *build.CallExpr:
			m.call(s, in, env, depth)
		}
	})
}

func walkBody(def *build.DefStmt, visit func(e, parent build.Expr)) {
	for _, stmt := range def.Body {
		build.Walk(stmt, func(e build.Expr, stack []build.Expr) {
			var parent build.Expr
			if len(stack) > 0 {
				parent = stack[len(stack)-1]
			}
			visit(e, parent)
		})
	}
}

func idents(expr build.Expr) []string {
	var names []string
	build.Walk(expr, func(e build.Expr, _ []build.Expr) {
		if id, ok := e.(*build.Ident); ok {
			names = append(names, id.Name)
		}
	})
	return names
}

func parameters(def *build.DefStmt) []string {
	var names []string
	for _, param := range def.Params {
		if name, _ := parameter(param); name != "" {
			names = append(names, name)
		}
	}
	return names
}

func parameter(param build.Expr) (string, build.Expr) {
	switch p := param.(type) {
	case *build.Ident:
		return p.Name, nil
	case *build.TypedIdent:
		return parameter(p.Ident)
	case *build.AssignExpr:
		name, _ := parameter(p.LHS)
		return name, p.RHS
	case *build.UnaryExpr:
		if p.X != nil {
			return parameter(p.X)
		}
	}
	return "", nil
}

func keyword(arg build.Expr) (string, build.Expr) {
	if assign, ok := arg.(*build.AssignExpr); ok {
		if key, keyOK := assign.LHS.(*build.Ident); keyOK {
			return key.Name, assign.RHS
		}
	}
	return "", arg
}

func bind(def *build.DefStmt, call *build.CallExpr, caller map[string]string) map[string]string {
	env := make(map[string]string)
	starred := slices.ContainsFunc(call.List, func(arg build.Expr) bool {
		_, star := arg.(*build.UnaryExpr)
		return star
	})
	for _, param := range def.Params {
		name, value := parameter(param)
		if name == "" {
			continue
		}
		env[name] = anyName
		if _, literal := value.(*build.StringExpr); literal && !starred {
			env[name] = namePattern(value, nil)
		}
	}
	for i, arg := range call.List {
		name, value := keyword(arg)
		if name == "" && i < len(def.Params) {
			if _, star := def.Params[i].(*build.UnaryExpr); !star {
				name, _ = parameter(def.Params[i])
			}
		}
		if _, known := env[name]; known {
			env[name] = namePattern(value, caller)
		}
	}
	return env
}

func hasOutputAttrs(made *build.CallExpr, forwarded bool) bool {
	for _, arg := range made.List {
		switch key, value := keyword(arg); key {
		case "":
			if _, star := arg.(*build.UnaryExpr); star {
				return true
			}
		case "outputs":
			return true
		case "attrs":
			attrs, ok := value.(*build.DictExpr)
			if !ok || slices.ContainsFunc(attrs.List, func(kv *build.KeyValueExpr) bool {
				attr, attrOK := kv.Value.(*build.CallExpr)
				if !attrOK {
					return true
				}
				fn, attrOK := attr.X.(*build.DotExpr)
				if !attrOK || !strings.HasPrefix(fn.Name, "output") {
					return !attrOK
				}
				key, attrOK := kv.Key.(*build.StringExpr)
				return forwarded || !attrOK || key.Value != "out" && key.Value != "outs"
			}) {
				return true
			}
		}
	}
	return false
}

func listPatterns(expr build.Expr, env map[string]string) []string {
	switch e := expr.(type) {
	case *build.ListExpr:
		var out []string
		for _, item := range e.List {
			out = append(out, namePattern(item, env))
		}
		return out
	case *build.Comprehension:
		if _, dict := e.Body.(*build.KeyValueExpr); !dict {
			return []string{namePattern(e.Body, env)}
		}
	case *build.BinaryExpr:
		if e.Op == "+" {
			_, left := e.X.(*build.ListExpr)
			_, right := e.Y.(*build.ListExpr)
			if left || right {
				return append(listPatterns(e.X, env), listPatterns(e.Y, env)...)
			}
		}
	}
	return []string{namePattern(expr, env)}
}

func namePattern(expr build.Expr, env map[string]string) string {
	switch e := expr.(type) {
	case *build.StringExpr:
		return regexp.QuoteMeta(e.Value)
	case *build.Ident:
		if pattern, ok := env[e.Name]; ok {
			return pattern
		}
	case *build.ParenExpr:
		return namePattern(e.X, env)
	case *build.BinaryExpr:
		if e.Op == "+" {
			return namePattern(e.X, env) + namePattern(e.Y, env)
		}
		if template, ok := e.X.(*build.StringExpr); ok && e.Op == "%" {
			return templatePattern(percentVerb, template.Value)
		}
	case *build.CallExpr:
		if fn, ok := e.X.(*build.DotExpr); ok && fn.Name == "format" {
			if template, templateOK := fn.X.(*build.StringExpr); templateOK {
				return templatePattern(formatField, template.Value)
			}
		}
	}
	return anyName
}

func templatePattern(field *regexp.Regexp, template string) string {
	pieces := field.Split(template, -1)
	for i, piece := range pieces {
		pieces[i] = regexp.QuoteMeta(piece)
	}
	return strings.Join(pieces, anyName)
}
