package common

import (
	"fmt"
	"os"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/buildtools/build"
)

func Addends(expr build.Expr) []build.Expr {
	switch e := expr.(type) {
	case nil:
		return nil
	case *build.ParenExpr:
		return Addends(e.X)
	case *build.BinaryExpr:
		if e.Op == "+" {
			return append(Addends(e.X), Addends(e.Y)...)
		}
	}
	return []build.Expr{expr}
}

func ReadItems(file *rule.File, expr build.Expr) (items []*build.StringExpr, unread []build.Expr) {
	if file == nil || file.File == nil {
		return readItems(nil, expr)
	}
	return readItems(file.File.Stmt, expr)
}

func readItems(stmts []build.Expr, expr build.Expr) (items []*build.StringExpr, unread []build.Expr) {
	read := func(stmts []build.Expr, exprs ...build.Expr) {
		for _, x := range exprs {
			more, missed := readItems(stmts, x)
			items, unread = append(items, more...), append(unread, missed...)
		}
	}
	for _, part := range Addends(expr) {
		switch e := part.(type) {
		case *build.ListExpr:
			for _, item := range e.List {
				value := item
				if name, ok := item.(*build.Ident); ok {
					value, _ = constant(stmts, name.Name)
				}
				if s, ok := value.(*build.StringExpr); ok {
					items = append(items, s)
				} else {
					unread = append(unread, item)
				}
			}
			continue
		case *build.DictExpr:
			for _, branch := range e.List {
				read(stmts, branch.Value)
			}
			continue
		case *build.Ident:
			if value, before := constant(stmts, e.Name); value != nil {
				read(before, value)
				continue
			}
		case *build.CallExpr:
			if IsSelect(e) {
				for _, arg := range e.List {
					if _, keyword := arg.(*build.AssignExpr); !keyword {
						read(stmts, arg)
					}
				}
				continue
			}
		}
		unread = append(unread, part)
	}
	return items, unread
}

func constant(stmts []build.Expr, name string) (value build.Expr, before []build.Expr) {
	for i, stmt := range stmts {
		assign, ok := stmt.(*build.AssignExpr)
		if !ok {
			continue
		}
		if target, targetOK := assign.LHS.(*build.Ident); !targetOK || target.Name != name {
			continue
		}
		if value != nil || assign.Op != "=" {
			return nil, nil
		}
		value, before = assign.RHS, stmts[:i]
	}
	return value, before
}

func addItems(expr build.Expr, added []build.Expr) (build.Expr, bool) {
	switch e := expr.(type) {
	case *build.ListExpr:
		list := *e
		list.List = insertSorted(slices.Clone(e.List), added)
		return &list, true
	case *build.ParenExpr:
		paren := *e
		var ok bool
		paren.X, ok = addItems(e.X, added)
		return &paren, ok
	case *build.BinaryExpr:
		if e.Op != "+" {
			break
		}
		sum := *e
		var ok bool
		if sum.Y, ok = addItems(e.Y, added); !ok {
			sum.X, ok = addItems(e.X, added)
		}
		return &sum, ok
	}
	return expr, false
}

func dropItems(expr build.Expr, drop func(build.Expr) bool) build.Expr {
	switch e := expr.(type) {
	case *build.ListExpr:
		kept := slices.DeleteFunc(slices.Clone(e.List), drop)
		if len(kept) == len(e.List) {
			return e
		}
		if len(kept) == 0 {
			return nil
		}
		list := *e
		list.List = kept
		return &list
	case *build.ParenExpr:
		paren := *e
		if paren.X = dropItems(e.X, drop); paren.X == nil {
			return nil
		}
		return &paren
	case *build.BinaryExpr:
		if e.Op != "+" {
			break
		}
		sum := *e
		sum.X, sum.Y = dropItems(e.X, drop), dropItems(e.Y, drop)
		if sum.X == nil {
			return sum.Y
		}
		if sum.Y == nil {
			return sum.X
		}
		return &sum
	}
	return expr
}

func NoticeUnread(from label.Label, attr string, unread []build.Expr, missing []string) {
	if len(unread) == 0 || len(missing) == 0 {
		return
	}
	var names []string
	for _, expr := range unread {
		names = append(names, build.FormatString(expr))
	}
	slices.Sort(names)
	fmt.Fprintf(os.Stderr, "%s: cannot read %s in %s, so nothing was added; make sure %s lists %s\n",
		from, strings.Join(slices.Compact(names), ", "), attr, attr, strings.Join(missing, ", "))
}
