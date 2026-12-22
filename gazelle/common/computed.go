package common

import (
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const computedKey = "dx_computed_attrs"

var globs sync.Map

func callsNamed(call *build.CallExpr, names ...string) bool {
	switch fn := call.X.(type) {
	case *build.Ident:
		return slices.Contains(names, fn.Name)
	case *build.DotExpr:
		return slices.Contains(names, fn.Name)
	}
	return false
}

func IsSelect(call *build.CallExpr) bool { return callsNamed(call, "select", "with_or", "on_windows") }

func ExprSources(file *rule.File, expr build.Expr) []string {
	var out []string
	add := func(exprs ...build.Expr) {
		for _, x := range exprs {
			out = append(out, ExprSources(file, x)...)
		}
	}
	switch e := expr.(type) {
	case *build.StringExpr:
		return []string{e.Value}
	case *build.ListExpr:
		add(e.List...)
	case *build.ParenExpr:
		add(e.X)
	case *build.BinaryExpr:
		add(e.X, e.Y)
	case *build.DictExpr:
		for _, kv := range e.List {
			add(kv.Value)
		}
	case *build.CallExpr:
		if callsNamed(e, "glob") {
			return globSources(file, e)
		}
		for _, arg := range e.List {
			if _, keyword := arg.(*build.AssignExpr); !keyword {
				add(arg)
			}
		}
	}
	return out
}

type globCall struct{ include, exclude []string }

func parseGlob(call *build.CallExpr) globCall {
	var g globCall
	for i, arg := range call.List {
		name := ""
		if i < 2 {
			name = []string{"include", "exclude"}[i]
		}
		if assign, ok := arg.(*build.AssignExpr); ok {
			if key, ok := assign.LHS.(*build.Ident); ok {
				name, arg = key.Name, assign.RHS
			}
		}
		switch name {
		case "include":
			g.include = append(g.include, ExprSources(nil, arg)...)
		case "exclude":
			g.exclude = append(g.exclude, ExprSources(nil, arg)...)
		}
	}
	return g
}

func (g globCall) reaches(dir string) bool {
	segments := strings.Split(dir, "/")
	return slices.ContainsFunc(g.include, func(pattern string) bool {
		return slices.ContainsFunc(expandBraces(pattern), func(p string) bool { return matchesBelow(strings.Split(p, "/"), segments) })
	}) && !slices.ContainsFunc(g.exclude, func(pattern string) bool {
		whole := strings.TrimSuffix(pattern, "/*")
		return path.Base(whole) == "**" && MatchGlob(whole, dir)
	})
}

func matchesBelow(pat, dir []string) bool {
	if len(pat) == 0 {
		return false
	}
	if pat[0] == "**" || len(dir) == 0 {
		return true
	}
	ok, _ := path.Match(pat[0], dir[0])
	return ok && matchesBelow(pat[1:], dir[1:])
}

func matchesAny(patterns []string, name string) bool {
	return slices.ContainsFunc(patterns, func(pattern string) bool { return MatchGlob(pattern, name) })
}

func globSources(file *rule.File, call *build.CallExpr) []string {
	if file == nil || file.Path == "" {
		return nil
	}
	if found, ok := globs.Load(call); ok {
		return found.([]string)
	}
	g := parseGlob(call)
	dir := filepath.Dir(file.Path)
	var out []string
	err := WalkFollow(os.DirFS(dir), ".", func(name string, isDir bool) error {
		if !isDir {
			if matchesAny(g.include, name) && !matchesAny(g.exclude, name) {
				out = append(out, name)
			}
			return nil
		}
		if !g.reaches(name) || slices.ContainsFunc(config.DefaultValidBuildFileNames, func(build string) bool {
			return RegularFile(filepath.Join(dir, filepath.FromSlash(name), build))
		}) {
			return fs.SkipDir
		}
		return nil
	})
	if err != nil {
		FailRead(Errors.failFor("glob"), "glob", file.Pkg, strings.Join(g.include, ", "), err)
	}
	globs.Store(call, out)
	return out
}

func globbedByDir(file *rule.File, call *build.CallExpr) []string {
	if !callsNamed(call, "glob") {
		return nil
	}
	var named []string
	for _, pattern := range parseGlob(call).include {
		if root, _, nested := strings.Cut(pattern, "/"); nested && !strings.ContainsAny(root, "*?[{") {
			named = append(named, pattern)
		}
	}
	if len(named) == 0 {
		return nil
	}
	return slices.DeleteFunc(slices.Clone(globSources(file, call)), func(src string) bool { return !matchesAny(named, src) })
}

func splitSelects(expr build.Expr) (list *build.ListExpr, selects []build.Expr, ok bool) {
	switch e := expr.(type) {
	case *build.ListExpr:
		return e, nil, true
	case *build.ParenExpr:
		return splitSelects(e.X)
	case *build.CallExpr:
		return &build.ListExpr{}, []build.Expr{e}, IsSelect(e)
	case *build.BinaryExpr:
		left, leftSelects, leftOK := splitSelects(e.X)
		right, rightSelects, rightOK := splitSelects(e.Y)
		if e.Op != "+" || !leftOK || !rightOK {
			return nil, nil, false
		}
		joined := &build.ListExpr{List: slices.Concat(left.List, right.List), ForceMultiLine: left.ForceMultiLine || right.ForceMultiLine}
		return joined, append(leftSelects, rightSelects...), true
	}
	return nil, nil, false
}

type selectKeeper struct {
	pkg       string
	generated build.Expr
}

func KeepSelects(pkg string, items []string) rule.Merger {
	return selectKeeper{pkg: pkg, generated: rule.ExprFromValue(items)}
}

func (k selectKeeper) BzlExpr() build.Expr { return k.generated }

func (k selectKeeper) Merge(old build.Expr) build.Expr {
	generated, literal := k.generated.(*build.ListExpr)
	list, selects, ok := splitSelects(old)
	if !literal || !ok {
		return old
	}
	absolute := func(value string) string {
		if l, err := label.Parse(value); err == nil {
			return l.Abs("", k.pkg).String()
		}
		return value
	}
	gated := make(map[string]bool)
	for _, sel := range selects {
		for _, value := range ExprSources(nil, sel) {
			gated[absolute(value)] = true
		}
	}
	plain := &build.ListExpr{ForceMultiLine: generated.ForceMultiLine}
	for _, item := range generated.List {
		if s, ok := item.(*build.StringExpr); !ok || !gated[absolute(s.Value)] {
			plain.List = append(plain.List, item)
		}
	}
	var out build.Expr
	if merged := rule.MergeList(plain, list); merged != nil {
		out = merged
	}
	for _, sel := range selects {
		out = Plus(out, sel)
	}
	return out
}

func Plus(x, y build.Expr) build.Expr {
	if x == nil {
		return y
	}
	return &build.BinaryExpr{X: x, Op: "+", Y: y}
}

func markComputed(args language.GenerateArgs, kinds map[string]rule.KindInfo, gen []*rule.Rule) {
	for r, old := range regenerated(args.File, gen) {
		computed := make(map[string]build.Expr)
		for _, attr := range old.AttrKeys() {
			if !kinds[r.Kind()].MergeableAttrs[attr] && !kinds[r.Kind()].ResolveAttrs[attr] {
				continue
			}
			_, selects, ok := splitSelects(old.Attr(attr))
			if len(selects) > 0 && ok || !ok && slices.Contains([]string{"srcs", "hdrs"}, attr) {
				computed[attr] = old.Attr(attr)
			}
		}
		if len(computed) > 0 {
			r.SetPrivateAttr(computedKey, computed)
			KeepComputed(r, args.Rel)
		}
	}
}

func KeepComputed(r *rule.Rule, pkg string) {
	computed, _ := r.PrivateAttr(computedKey).(map[string]build.Expr)
	for attr, old := range computed {
		generated := r.Attr(attr)
		switch generated.(type) {
		case nil:
			generated = &build.ListExpr{}
		case *build.ListExpr:
		default:
			generated = old
		}
		r.SetAttr(attr, selectKeeper{pkg: pkg, generated: generated})
	}
}
