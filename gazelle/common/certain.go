package common

import (
	"math"
	"reflect"
	"slices"
	"strconv"

	"github.com/bazelbuild/buildtools/build"
)

type bounds struct{ least, most int }

func (b bounds) below(other bounds) truth {
	switch {
	case b.most < other.least:
		return truthYes
	case b.least >= other.most:
		return truthNo
	}
	return truthUnknown
}

func (b bounds) compare(op string, other bounds) truth {
	switch op {
	case "<":
		return b.below(other)
	case ">":
		return other.below(b)
	case "<=":
		return other.below(b).negate()
	case ">=":
		return b.below(other).negate()
	}
	same := truthUnknown
	switch {
	case b == other && b.least == b.most:
		same = truthYes
	case b.below(other) == truthYes || other.below(b) == truthYes:
		same = truthNo
	}
	if op == "!=" {
		return same.negate()
	}
	return same
}

func starlarkNumber(b bounds) starlarkValue {
	number := unreadValue
	number.number = &b
	return number
}

func (v starlarkValue) length() bounds {
	switch {
	case v.keys != nil:
		sure := bounds{most: len(v.keys)}
		for key, value := range v.keys {
			if key != "\x00" && !value.varies {
				sure.least++
			}
		}
		if v.open || v.unread {
			sure.most = math.MaxInt
		}
		return sure
	case v.list:
		sure := bounds{len(v.items), len(v.items)}
		if v.loose && len(v.items) > 0 {
			sure = bounds{1, math.MaxInt}
		}
		if v.unread {
			sure.most = math.MaxInt
		}
		return sure
	case v.unread || v.varies || len(v.items) == 0:
		return bounds{0, math.MaxInt}
	}
	sure := bounds{math.MaxInt, 0}
	for _, item := range v.items {
		sure.least, sure.most = min(sure.least, len(item)), max(sure.most, len(item))
	}
	return sure
}

func (v starlarkValue) certainTruth() truth {
	switch {
	case v.varies:
		return truthUnknown
	case v.number != nil:
		return v.number.compare("!=", bounds{})
	case v.keys != nil:
		return v.length().compare(">", bounds{})
	}
	return v.truth()
}

func (v starlarkValue) shared(other starlarkValue) starlarkValue {
	switch {
	case reflect.DeepEqual(v, other):
		return v
	case v.keys != nil && other.keys != nil:
		out := starlarkValue{keys: make(map[string]starlarkValue), unread: v.unread || other.unread, open: v.open || other.open}
		for key, value := range v.keys {
			out.keys[key] = value.sharedKey(other.keys, key)
		}
		for key, value := range other.keys {
			out.keys[key] = value.sharedKey(v.keys, key)
		}
		return out
	case v.list && other.list:
		out := unreadValue
		out.list, out.loose = true, v.loose || other.loose
		for _, item := range v.items {
			if slices.Contains(other.items, item) {
				out.items = append(out.items, item)
			}
		}
		return out
	}
	return unreadValue
}

func (v starlarkValue) sharedKey(others map[string]starlarkValue, key string) starlarkValue {
	other, found := others[key]
	value := unreadValue
	if found {
		value = v.shared(other)
	}
	value.varies = !found || v.varies || other.varies
	return value
}

func (v starlarkValue) asElement() starlarkValue {
	if v.list || v.keys != nil {
		v = unreadValue
	}
	return starlarkValue{items: v.items, list: true, loose: len(v.items) > 1, unread: v.unread || len(v.items) == 0}
}

func (s starlarkScope) keepShared(other starlarkScope) {
	for name, value := range s.vars {
		s.vars[name] = unreadValue
		if changed, bound := other.vars[name]; bound {
			s.vars[name] = value.shared(changed)
		}
	}
	for name := range other.vars {
		if _, bound := s.vars[name]; !bound {
			s.vars[name] = unreadValue
		}
	}
}

func overlaidCertain(v, other starlarkValue) starlarkValue {
	if other.keys == nil || other.unread || other.open {
		v = unreadValue
	}
	return v.overlaid(other)
}

func (m *starlarkRunner) glued(x, y starlarkValue) starlarkValue {
	if m.certain && !x.list && !y.list && len(x.items) > 1 && len(y.items) > 1 {
		return unreadValue
	}
	return concat(x, y)
}

func (m *starlarkRunner) visitCertain(expr build.Expr, in starlarkScope) (visited bool) {
	visit := func(expr build.Expr) func(starlarkScope) ending {
		return func(in starlarkScope) ending {
			m.visit(expr, in)
			return runsOn
		}
	}
	switch e := expr.(type) {
	case *build.ConditionalExpr:
		m.visit(e.Test, in)
		m.fork(m.truth(e.Test, in), in, visit(e.Then), visit(e.Else))
		return true
	case *build.BinaryExpr:
		if e.Op != "and" && e.Op != "or" {
			return false
		}
		m.visit(e.X, in)
		holds := m.truth(e.X, in)
		if e.Op == "or" {
			holds = holds.negate()
		}
		m.fork(holds, in, visit(e.Y), visit(nil))
		return true
	case *build.Comprehension:
		m.visitComprehensionCertain(e, in)
		return true
	case *build.CallExpr:
		m.visitParts(e, in)
		if method, ok := e.X.(*build.DotExpr); ok && slices.Contains([]string{"get", "pop", "setdefault"}, method.Name) {
			delete(m.reads, e)
			m.reads[e] = m.method(method, e, in)
		}
		m.mutate(e, in)
		m.onCall(e, in)
		return true
	}
	return false
}

func (m *starlarkRunner) loopCertain(s *build.ForStmt, in starlarkScope) ending {
	holds := m.truth(s.X, in)
	if holds == truthNo {
		return runsOn
	}
	body := in.child()
	body.unsure = in.unsure || holds != truthYes
	changed := changedNames(s.Body)
	for _, name := range changed {
		if _, bound := body.vars[name]; bound {
			body.vars[name] = unreadValue
		}
	}
	m.bindLoop(s.Vars, s.X, in, body)
	returns, stops := false, false
	for _, stmt := range s.Body {
		build.Walk(stmt, func(e build.Expr, _ []build.Expr) {
			switch e := e.(type) {
			case *build.ReturnStmt:
				returns = true
			case *build.BranchStmt:
				stops = stops || e.Token == "break"
			}
		})
	}
	names := idents(s.Vars)
	if returns || stops {
		for _, name := range names {
			body.vars[name] = unreadValue
		}
	}
	m.run(s.Body, body)
	for name := range body.vars {
		if _, bound := in.vars[name]; !bound || slices.Contains(changed, name) || slices.Contains(names, name) {
			in.vars[name] = unreadValue
		}
	}
	if returns {
		return mayEnd
	}
	return runsOn
}

func (m *starlarkRunner) comprehensionCertain(e *build.Comprehension, in starlarkScope, visit bool) (inner starlarkScope, runs truth) {
	inner, runs = in.child(), truthYes
	for _, clause := range e.Clauses {
		var condition build.Expr
		loop, loops := clause.(*build.ForClause)
		if loops {
			condition = loop.X
		} else if filter, ok := clause.(*build.IfClause); ok {
			condition = filter.Cond
		}
		if visit {
			m.visit(condition, inner)
		}
		if holds := m.truth(condition, inner); holds == truthNo || runs == truthYes {
			runs = holds
		}
		if loops {
			m.bindLoop(loop.Vars, loop.X, inner, inner)
		}
		inner.unsure = in.unsure || runs != truthYes
	}
	return inner, runs
}

func (m *starlarkRunner) visitComprehensionCertain(e *build.Comprehension, in starlarkScope) {
	inner, runs := m.comprehensionCertain(e, in, true)
	if runs != truthNo {
		m.visit(e.Body, inner)
	}
	for _, clause := range e.Clauses {
		if loop, ok := clause.(*build.ForClause); ok {
			for _, name := range idents(loop.Vars) {
				delete(inner.vars, name)
				if outer, bound := in.vars[name]; bound {
					inner.vars[name] = outer
				}
			}
		}
	}
	in.keepShared(inner)
}

func (m *starlarkRunner) evalComprehensionCertain(e *build.Comprehension, in starlarkScope) starlarkValue {
	inner, runs := m.comprehensionCertain(e, in, false)
	if _, dict := e.Body.(*build.KeyValueExpr); dict {
		return unreadValue
	}
	switch runs {
	case truthYes:
		value := m.eval(e.Body, inner).asElement()
		value.loose = true
		return value
	case truthNo:
		return starlarkValue{list: true}
	case truthUnknown:
	}
	return unreadValue.asList()
}

func (m *starlarkRunner) mutateCertain(method *build.DotExpr, call *build.CallExpr, in starlarkScope) {
	if !slices.Contains(mutators, method.Name) {
		return
	}
	name := rootName(method.X)
	old, bound := in.vars[name]
	if !bound {
		return
	}
	changed := unreadValue
	if _, direct := method.X.(*build.Ident); direct && len(call.List) > 0 {
		value := m.eval(call.List[0], in)
		key, literal := value.single()
		switch method.Name {
		case "append":
			changed = concat(old, value.asElement())
		case "extend":
			if !value.list {
				value = unreadValue
			}
			changed = concat(old, value.asList())
		case "update":
			changed = overlaidCertain(old, m.dict(call, in))
		case "pop":
			if literal {
				changed = old.without(key)
			}
		case "setdefault":
			if literal {
				value = m.method(method, call, in)
				value.varies = false
				changed = old.with(key, value)
			}
		}
	}
	in.vars[name] = changed
}

var mutators = []string{"add", "append", "clear", "discard", "extend", "insert", "pop", "popitem", "remove", "setdefault", "update"}

func rootName(expr build.Expr) string {
	switch e := expr.(type) {
	case *build.Ident:
		return e.Name
	case *build.ParenExpr:
		return rootName(e.X)
	case *build.DotExpr:
		return rootName(e.X)
	case *build.IndexExpr:
		return rootName(e.X)
	case *build.CallExpr:
		return rootName(e.X)
	}
	return ""
}

func changedNames(stmts []build.Expr) []string {
	var names []string
	for _, stmt := range stmts {
		switch s := stmt.(type) {
		case *build.AssignExpr:
			names = append(names, idents(s.LHS)...)
		case *build.IfStmt:
			names = append(names, changedNames(slices.Concat(s.True, s.False))...)
		case *build.ForStmt:
			names = append(names, slices.Concat(idents(s.Vars), changedNames(s.Body))...)
		}
		build.Walk(stmt, func(e build.Expr, _ []build.Expr) {
			if call, ok := e.(*build.CallExpr); ok {
				if method, dotted := call.X.(*build.DotExpr); dotted && slices.Contains(mutators, method.Name) {
					names = append(names, rootName(method.X))
				}
			}
		})
	}
	return names
}

func (m *starlarkRunner) evalCertain(expr build.Expr, in starlarkScope) (value starlarkValue, known bool) {
	switch e := expr.(type) {
	case *build.LiteralExpr:
		if number, err := strconv.Atoi(e.Token); err == nil {
			return starlarkNumber(bounds{number, number}), true
		}
	case *build.IndexExpr:
		if key, literal := m.eval(e.Y, in).single(); literal {
			value, _ = m.eval(e.X, in).key(key)
			return value, true
		}
		return unreadValue, true
	case *build.SliceExpr:
		return unreadValue, true
	case *build.Comprehension:
		return m.evalComprehensionCertain(e, in), true
	case *build.CallExpr:
		return m.callCertain(e, in)
	}
	return starlarkValue{}, false
}

func (m *starlarkRunner) callCertain(call *build.CallExpr, in starlarkScope) (value starlarkValue, known bool) {
	if IsSelect(call) && len(call.List) > 0 {
		value = m.eval(call.List[0], in).branches()
		value.unread = true
		return value, true
	}
	if method, ok := call.X.(*build.DotExpr); ok {
		if read, visited := m.reads[call]; visited {
			return read, true
		}
		return unreadValue, slices.Contains([]string{"keys", "values"}, method.Name)
	}
	if len(call.List) == 0 || !slices.Contains(pureFunctions, callName(call)) || !in.file.builtin(call, callName(call)) {
		return starlarkValue{}, false
	}
	switch callName(call) {
	case "len":
		return starlarkNumber(m.eval(call.List[0], in).length()), true
	case "list", "sorted", "tuple", "set", "depset", "reversed":
		if value = m.eval(call.List[0], in); !value.list {
			value = unreadValue
		}
		return value.asList(), true
	case "str":
		if value = m.eval(call.List[0], in); value.list || len(value.items) == 0 {
			value = unreadValue
		}
		return value, true
	case "Label", "dict", "glob", "package_name", "package_relative_label":
		return starlarkValue{}, false
	}
	return unreadValue, true
}

func callName(call *build.CallExpr) string {
	if name, ok := call.X.(*build.Ident); ok {
		return name.Name
	}
	return ""
}

func (m *starlarkRunner) dictCertain(call *build.CallExpr, in starlarkScope) starlarkValue {
	out := starlarkValue{keys: make(map[string]starlarkValue)}
	for _, arg := range call.List {
		if key, value := keyword(arg); key != "" {
			out = out.with(key, m.eval(value, in))
			continue
		}
		if star, ok := arg.(*build.UnaryExpr); ok {
			arg = star.X
		}
		value := m.eval(arg, in)
		if value.keys == nil {
			value = unreadValue
		}
		out = out.overlaid(value)
	}
	return out
}
