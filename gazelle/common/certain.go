package common

import (
	"maps"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"unsafe"

	"github.com/bazelbuild/buildtools/build"
)

type ending int

const (
	runsOn ending = iota
	mayEnd
	skips
	stops
	ends
	fails
)

type certainClaim struct {
	key   string
	apply func()
}

func (m *starlarkRunner) claimCertain(key string, apply func()) {
	if !m.certain {
		apply()
		return
	}
	m.claims = append(m.claims, certainClaim{key, apply})
}

func (s starlarkScope) keepShared(other starlarkScope) {
	kept := make(map[string]starlarkValue)
	for name, value := range s.vars {
		changed := other.vars[name]
		switch {
		case value.same(changed):
			kept[name] = value
		case s.aliased(name) || other.aliased(name):
			kept[name] = unreadValue
		default:
			kept[name] = value.shared(changed)
		}
	}
	for name := range other.vars {
		if _, bound := s.vars[name]; !bound {
			kept[name] = unreadValue
		}
	}
	maps.Copy(s.vars, kept)
}

func (s starlarkScope) aliased(name string) bool {
	for other, value := range s.vars {
		if other != name && value.holds(s.vars[name]) {
			return true
		}
	}
	return false
}

func (s starlarkScope) change(target build.Expr, old, changed starlarkValue) {
	s.forget(old)
	if name, direct := target.(*build.Ident); direct {
		s.vars[name.Name] = changed
	}
}

func (s starlarkScope) forget(changed starlarkValue) {
	unknown := changed.unread && changed.number == nil && !changed.mutable()
	for name, value := range s.vars {
		if value.holds(changed) || unknown && value.mutable() {
			s.vars[name] = unreadValue
		}
	}
}

func (v starlarkValue) mutable() bool { return v.list || v.keys != nil }

func (v starlarkValue) same(other starlarkValue) bool {
	if v.keys != nil && other.keys != nil {
		return reflect.ValueOf(v.keys).Pointer() == reflect.ValueOf(other.keys).Pointer()
	}
	return v.list && other.list && unsafe.SliceData(v.items) == unsafe.SliceData(other.items)
}

func (v starlarkValue) holds(part starlarkValue) bool {
	return v.same(part) || slices.ContainsFunc(slices.Collect(maps.Values(v.keys)), func(value starlarkValue) bool { return value.holds(part) })
}

func (v starlarkValue) shared(other starlarkValue) starlarkValue {
	if reflect.DeepEqual(v, other) {
		return v
	}
	if v.keys == nil || other.keys == nil {
		return unreadValue
	}
	out := starlarkValue{keys: make(map[string]starlarkValue), unread: v.unread || other.unread, open: v.open || other.open}
	for _, key := range slices.AppendSeq(slices.Collect(maps.Keys(v.keys)), maps.Keys(other.keys)) {
		left, first := v.keys[key]
		right, second := other.keys[key]
		out.keys[key] = left.shared(right)
		if !first || !second || left.varies || right.varies {
			out.keys[key] = variedValue
		}
	}
	return out
}

func (v starlarkValue) updated(other starlarkValue) starlarkValue {
	if other.keys == nil || other.unread || other.open {
		v = unreadValue
	}
	for key, value := range other.keys {
		if old, found := v.keys[key]; value.varies && found && !old.varies {
			value = unreadValue
		}
		v = v.with(key, value)
	}
	return v
}

func (v starlarkValue) plus(other starlarkValue) starlarkValue {
	return starlarkValue{items: append(append(make([]string, 0, len(v.items)+len(other.items)+1), v.items...), other.items...), list: true, unread: !v.exactList() || !other.exactList()}
}

func (v starlarkValue) exactList() bool { return v.list && !v.unread && !v.open }

func (s starlarkScope) item(v starlarkValue) starlarkValue {
	item, literal := v.single()
	if v.mutable() {
		s.forget(v)
	}
	if !literal {
		return unreadValue.asList()
	}
	return starlarkValue{items: []string{item}, list: true}
}

func (v starlarkValue) length() (int, bool) {
	if v.keys == nil {
		text, literal := v.single()
		return max(len(v.items), len(text)), literal && text != "" || v.exactList()
	}
	for _, value := range v.keys {
		if value.varies {
			return 0, false
		}
	}
	return len(v.keys), !v.unread && !v.open
}

func (v starlarkValue) certainTruth() truth {
	if v.number != nil {
		return truthOf(*v.number != 0)
	}
	for _, value := range v.keys {
		if !value.varies {
			return truthYes
		}
	}
	if len(v.keys) > 0 {
		return truthUnknown
	}
	return v.truth()
}

func (v starlarkValue) has(part starlarkValue) truth {
	if item, literal := part.single(); literal && slices.Contains(v.items, item) && v.list {
		return truthYes
	}
	return contains(v, part)
}

func (v starlarkValue) compare(op string, other starlarkValue) truth {
	switch op {
	case "in":
		return other.has(v)
	case "not in":
		return other.has(v).negate()
	case "!=":
		return v.compare("==", other).negate()
	case ">":
		return other.compare("<", v)
	case "<=":
		return other.compare("<", v).negate()
	case ">=":
		return v.compare("<", other).negate()
	}
	switch {
	case v.number != nil && other.number != nil && op == "<":
		return truthOf(*v.number < *other.number)
	case v.number != nil && other.number != nil:
		return truthOf(*v.number == *other.number)
	case op == "<":
		return truthUnknown
	}
	return sameValue(v, other)
}

func starlarkNumber(number int) starlarkValue {
	value := unreadValue
	value.number = &number
	return value
}

func (m *starlarkRunner) execute(stmts []build.Expr, in starlarkScope) ending {
	for i, stmt := range stmts {
		end := runsOn
		switch s := stmt.(type) {
		case *build.LoadStmt:
		case *build.DefStmt:
			if !in.top {
				in.vars[s.Name] = unreadValue
			}
		case *build.AssignExpr:
			m.assignCertain(s, in)
		case *build.ReturnStmt:
			m.value(s.Result, in)
			end = ends
		case *build.IfStmt:
			end = m.fork(m.value(s.Cond, in).certainTruth(), in,
				func(in starlarkScope) ending { return m.execute(s.True, in) },
				func(in starlarkScope) ending { return m.execute(s.False, in) })
		case *build.ForStmt:
			end = m.repeat(s, in)
		case *build.BranchStmt:
			end = map[string]ending{"break": stops, "continue": skips}[s.Token]
		default:
			m.value(s, in)
			if call, ok := s.(*build.CallExpr); ok && in.file.builtin(call, "fail") {
				end = fails
			}
		}
		if end == mayEnd {
			for _, stmt := range stmts[i+1:] {
				m.blur(stmt, in)
			}
		}
		if end != runsOn {
			return end
		}
	}
	return runsOn
}

func (m *starlarkRunner) fork(holds truth, in starlarkScope, yes, no func(starlarkScope) ending) ending {
	switch holds {
	case truthYes:
		return yes(in)
	case truthNo:
		return no(in)
	case truthUnknown:
	}
	then, otherwise, before := in.child(), in.child(), m.claims
	m.claims = nil
	first, claimed := yes(then), m.claims
	m.claims = nil
	second, result := no(otherwise), mayEnd
	switch {
	case first == fails:
		then, claimed, result = otherwise, m.claims, second
	case second == fails:
		result = first
	default:
		then.keepShared(otherwise)
		claimed = slices.DeleteFunc(claimed, func(claim certainClaim) bool {
			return !slices.ContainsFunc(m.claims, func(other certainClaim) bool { return claim.key == other.key })
		})
		if first == second {
			result = first
		}
	}
	maps.Copy(in.vars, then.vars)
	m.claims = append(before, claimed...)
	return result
}

func (m *starlarkRunner) eitherCertain(holds truth, in starlarkScope, yes, no func(starlarkScope) starlarkValue) starlarkValue {
	var first, second starlarkValue
	m.fork(holds, in,
		func(in starlarkScope) ending { first = yes(in); return runsOn },
		func(in starlarkScope) ending { second = no(in); return runsOn })
	switch holds {
	case truthYes:
		return first
	case truthNo:
		return second
	case truthUnknown:
	}
	if !reflect.DeepEqual(first, second) {
		return unreadValue
	}
	if !first.same(second) {
		in.forget(first)
		in.forget(second)
	}
	return first
}

func (m *starlarkRunner) repeat(s *build.ForStmt, in starlarkScope) ending {
	over := m.value(s.X, in)
	result := mayEnd
	if over.exactList() {
		result = runsOn
		for _, item := range over.items {
			bindItem(s.Vars, item, in)
			if result = m.execute(s.Body, in); result != runsOn && result != skips {
				break
			}
		}
	}
	switch result {
	case ends, fails:
		return result
	case mayEnd:
		m.blur(s, in)
		if returns(s.Body) {
			return mayEnd
		}
	case runsOn, skips, stops:
	}
	return runsOn
}

func returns(stmts []build.Expr) (found bool) {
	for _, stmt := range stmts {
		build.Walk(stmt, func(e build.Expr, _ []build.Expr) {
			_, result := e.(*build.ReturnStmt)
			found = found || result
		})
	}
	return found
}

func bindItem(vars build.Expr, item string, in starlarkScope) {
	for _, name := range idents(vars) {
		in.vars[name] = unreadValue
	}
	if name, single := vars.(*build.Ident); single {
		in.vars[name.Name] = starlarkString(item)
	}
}

func (m *starlarkRunner) blur(code build.Expr, in starlarkScope) {
	build.Walk(code, func(e build.Expr, parents []build.Expr) {
		switch e := e.(type) {
		case *build.Comprehension:
			for _, clause := range e.Clauses {
				if loop, ok := clause.(*build.ForClause); ok {
					in.blurTarget(loop.Vars)
				}
			}
		case *build.AssignExpr:
			if len(parents) > 0 {
				if _, argument := parents[len(parents)-1].(*build.CallExpr); argument {
					return
				}
			}
			if e.Op != "=" {
				in.blurRoot(e.LHS)
			}
			in.blurTarget(e.LHS)
		case *build.ForStmt:
			in.blurTarget(e.Vars)
		case *build.CallExpr:
			if method, dotted := e.X.(*build.DotExpr); dotted && slices.Contains(mutators, method.Name) {
				in.blurRoot(method.X)
			}
			if _, bound := in.vars[callName(e)]; bound {
				in.forget(unreadValue)
			}
		case *build.Ident:
			if value := in.vars[e.Name]; value.mutable() && !onlyRead(parents) {
				in.forget(value)
			}
		}
	})
}

func onlyRead(parents []build.Expr) bool {
	for i, parent := range parents {
		switch parent := parent.(type) {
		case *build.CallExpr:
			if rootName(parent.X) == "native" || i == len(parents)-1 && slices.Contains(pureFunctions, callName(parent)) {
				return true
			}
		case *build.UnaryExpr:
			return true
		}
	}
	return false
}

func (s starlarkScope) blurTarget(target build.Expr) {
	if name := rootName(target); name != "" {
		if _, direct := target.(*build.Ident); !direct {
			s.blurRoot(target)
			return
		}
	}
	for _, name := range idents(target) {
		s.vars[name] = unreadValue
	}
}

func (s starlarkScope) blurRoot(target build.Expr) {
	name := rootName(target)
	value, bound := s.vars[name]
	if !bound {
		return
	}
	if _, direct := target.(*build.Ident); !direct {
		value = unreadValue
	}
	s.forget(value)
	s.vars[name] = unreadValue
}

func (m *starlarkRunner) passed(call *build.CallExpr, in starlarkScope) {
	if _, bound := in.vars[rootName(call.X)]; bound {
		in.forget(unreadValue)
	}
	for _, arg := range call.List {
		if _, starred := arg.(*build.UnaryExpr); starred {
			continue
		}
		if _, value := keyword(arg); m.eval(value, in).keys != nil {
			in.forget(m.eval(value, in))
		}
	}
}

func (m *starlarkRunner) assignCertain(s *build.AssignExpr, in starlarkScope) {
	value, op := m.value(s.RHS, in), strings.TrimSuffix(s.Op, "=")
	switch target := s.LHS.(type) {
	case *build.Ident:
		if op != "" {
			old := m.lookup(target.Name, in)
			value = combine(op, old, value)
			in.forget(old)
		}
		in.vars[target.Name] = value
	case *build.IndexExpr:
		old := m.value(target.X, in)
		key, literal := m.value(target.Y, in).single()
		if op != "" {
			value = combine(op, old.keys[key], value)
		}
		changed := unreadValue
		if literal && !old.list {
			changed = old.with(key, value)
		}
		in.change(target.X, old, changed)
	default:
		in.blurTarget(target)
	}
}

func combine(op string, x, y starlarkValue) starlarkValue {
	left, first := x.single()
	right, second := y.single()
	switch {
	case op == "|":
		return x.updated(y)
	case op == "+" && x.number != nil && y.number != nil:
		return starlarkNumber(*x.number + *y.number)
	case op == "+" && first && second:
		return starlarkString(left + right)
	case op == "+" && (x.list || y.list):
		return x.plus(y)
	}
	return unreadValue
}

func (m *starlarkRunner) value(expr build.Expr, in starlarkScope) starlarkValue {
	value := m.read(expr, in)
	if value.list && cap(value.items) == 0 {
		value.items = make([]string, 0, 1)
	}
	m.values[expr] = value
	return value
}

func (m *starlarkRunner) reread(expr build.Expr, in starlarkScope) starlarkValue {
	if _, name := expr.(*build.Ident); name {
		return m.value(expr, in)
	}
	return m.eval(expr, in)
}

func (m *starlarkRunner) read(expr build.Expr, in starlarkScope) starlarkValue {
	constant := func(value starlarkValue) func(starlarkScope) starlarkValue {
		return func(starlarkScope) starlarkValue { return value }
	}
	later := func(expr build.Expr) func(starlarkScope) starlarkValue {
		return func(in starlarkScope) starlarkValue { return m.value(expr, in) }
	}
	switch e := expr.(type) {
	case *build.StringExpr, *build.Ident:
		return m.evaluate(e, in)
	case *build.LiteralExpr:
		if number, err := strconv.Atoi(e.Token); err == nil {
			return starlarkNumber(number)
		}
	case *build.ParenExpr:
		return m.value(e.X, in)
	case *build.ListExpr:
		return m.elements(e.List, in)
	case *build.TupleExpr:
		return m.elements(e.List, in)
	case *build.SetExpr:
		out := m.elements(e.List, in)
		out.unread = true
		return out
	case *build.DictExpr:
		out := starlarkValue{keys: make(map[string]starlarkValue)}
		for _, kv := range e.List {
			key, literal := m.value(kv.Key, in).single()
			if value := m.value(kv.Value, in); literal {
				out = out.with(key, value)
			} else {
				out = unreadValue
			}
		}
		return out
	case *build.KeyValueExpr:
		m.value(e.Key, in)
		m.value(e.Value, in)
	case *build.UnaryExpr:
		if value := m.value(e.X, in); e.Op == "not" {
			return boolValue(value.certainTruth().negate())
		}
	case *build.ConditionalExpr:
		return m.eitherCertain(m.value(e.Test, in).certainTruth(), in, later(e.Then), later(e.Else))
	case *build.BinaryExpr:
		x := m.value(e.X, in)
		switch e.Op {
		case "or":
			return m.eitherCertain(x.certainTruth(), in, constant(x), later(e.Y))
		case "and":
			return m.eitherCertain(x.certainTruth(), in, later(e.Y), constant(x))
		}
		y := m.value(e.Y, in)
		x = m.reread(e.X, in)
		switch e.Op {
		case "==", "!=", "<", "<=", ">", ">=", "in", "not in":
			return boolValue(x.compare(e.Op, y))
		case "%":
			return m.binary(e, in).literal()
		}
		return combine(e.Op, x, y)
	case *build.IndexExpr:
		whole := m.value(e.X, in)
		if key, literal := m.value(e.Y, in).single(); literal {
			value, _ := whole.key(key)
			value.varies = false
			return value
		}
	case *build.CallExpr:
		return m.call(e, in)
	case *build.Comprehension:
		return m.collect(e, in)
	case *build.DotExpr:
		m.value(e.X, in)
	case *build.SliceExpr:
		for _, part := range []build.Expr{e.X, e.From, e.To, e.Step} {
			m.value(part, in)
		}
	}
	return unreadValue
}

func (v starlarkValue) literal() starlarkValue {
	if _, literal := v.single(); !literal {
		return unreadValue
	}
	return v
}

func (m *starlarkRunner) elements(exprs []build.Expr, in starlarkScope) starlarkValue {
	out := starlarkValue{list: true}
	for _, expr := range exprs {
		out = out.plus(in.item(m.value(expr, in)))
	}
	return out
}

func (m *starlarkRunner) collect(e *build.Comprehension, in starlarkScope) starlarkValue {
	outer := maps.Clone(in.vars)
	out := starlarkValue{list: true}
	m.expand(e, e.Clauses, in, &out)
	for _, clause := range e.Clauses {
		if loop, ok := clause.(*build.ForClause); ok {
			for _, name := range idents(loop.Vars) {
				delete(in.vars, name)
				if value, bound := outer[name]; bound {
					in.vars[name] = value
				}
			}
		}
	}
	if _, dict := e.Body.(*build.KeyValueExpr); dict {
		return unreadValue
	}
	return out
}

func (m *starlarkRunner) expand(e *build.Comprehension, clauses []build.Expr, in starlarkScope, out *starlarkValue) {
	if len(clauses) == 0 {
		item := in.item(m.value(e.Body, in))
		out.items, out.unread = append(out.items, item.items...), out.unread || item.unread
		return
	}
	known := false
	switch clause := clauses[0].(type) {
	case *build.ForClause:
		over := m.value(clause.X, in)
		if known = over.exactList(); known {
			for _, item := range over.items {
				bindItem(clause.Vars, item, in)
				m.expand(e, clauses[1:], in, out)
			}
		}
	case *build.IfClause:
		holds := m.value(clause.Cond, in).certainTruth()
		if known = holds != truthUnknown; holds == truthYes {
			m.expand(e, clauses[1:], in, out)
		}
	}
	if !known {
		m.blur(e, in)
		out.unread = true
	}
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
		if method, ok := e.X.(*build.DotExpr); ok {
			return rootName(method)
		}
	}
	return ""
}

func callName(call *build.CallExpr) string {
	if name, ok := call.X.(*build.Ident); ok {
		return name.Name
	}
	return ""
}

func argumentValue(arg build.Expr) build.Expr {
	_, value := keyword(arg)
	if star, ok := value.(*build.UnaryExpr); ok && (star.Op == "*" || star.Op == "**") {
		return star.X
	}
	return value
}

func (m *starlarkRunner) call(call *build.CallExpr, in starlarkScope) starlarkValue {
	method, dotted := call.X.(*build.DotExpr)
	name, receiver := callName(call), starlarkValue{}
	native, root := in.file.builtin(call, name), rootName(call.X)
	_, local := in.vars[root]
	if dotted {
		name, native = method.Name, callName(&build.CallExpr{X: method.X}) == "native"
		receiver = m.value(method.X, in)
	} else if name == "" {
		m.value(call.X, in)
	}
	for _, arg := range call.List {
		m.value(argumentValue(arg), in)
	}
	for _, arg := range call.List {
		m.reread(argumentValue(arg), in)
	}
	switch {
	case IsSelect(call) && len(call.List) > 0:
		value := m.eval(call.List[0], in).branches()
		value.unread = true
		return value
	case dotted && !native && (slices.Contains(pureMethods, name) || local && slices.Contains(mutators, name)):
		if _, named := method.X.(*build.Ident); named {
			receiver = m.value(method.X, in)
		}
		return m.apply(method, receiver, call, in)
	case !in.top:
		m.onCall(call, in)
	case !native:
		m.passed(call, in)
	}
	if !native {
		return unreadValue
	}
	if slices.Contains([]string{"Label", "dict", "glob", "package_name", "package_relative_label"}, name) {
		return m.evalCall(call, in)
	}
	if len(call.List) != 1 {
		return unreadValue
	}
	value := m.eval(call.List[0], in)
	switch name {
	case "len":
		if length, known := value.length(); known {
			return starlarkNumber(length)
		}
	case "bool":
		return boolValue(value.certainTruth())
	case "str":
		return value.literal()
	case "list", "tuple", "sorted", "reversed", "set", "depset":
		return value.relisted(name)
	}
	return unreadValue
}

func (v starlarkValue) relisted(by string) starlarkValue {
	if !v.list {
		return unreadValue
	}
	v.items = slices.Clone(v.items)
	switch by {
	case "sorted":
		slices.Sort(v.items)
	case "reversed":
		slices.Reverse(v.items)
	case "set", "depset":
		v.unread = true
	}
	return v
}

func (m *starlarkRunner) apply(method *build.DotExpr, receiver starlarkValue, call *build.CallExpr, in starlarkScope) starlarkValue {
	var first starlarkValue
	if len(call.List) > 0 {
		first = m.eval(call.List[0], in)
	}
	key, literal := first.single()
	result, changed := unreadValue, unreadValue
	switch method.Name {
	case "format":
		return m.method(method, call, in).literal()
	case "keys":
		return receiver
	case "startswith", "endswith":
		whole, known := receiver.single()
		matches := map[string]func(string, string) bool{"startswith": strings.HasPrefix, "endswith": strings.HasSuffix}[method.Name]
		if known && literal && len(call.List) == 1 {
			return boolValue(truthOf(matches(whole, key)))
		}
	case "get", "pop", "setdefault":
		if !literal {
			break
		}
		value, found := receiver.key(key)
		switch {
		case value.varies:
			value = unreadValue
		case !found && len(call.List) > 1:
			value = m.eval(call.List[1], in)
		case !found:
			value = starlarkValue{null: true}
		}
		result, changed = value, receiver.with(key, value)
		if method.Name == "pop" {
			changed = receiver.without(key)
		}
	case "append":
		changed = receiver.plus(in.item(first))
	case "extend":
		changed = receiver.plus(first)
	case "update":
		changed = receiver.updated(m.dict(call, in))
	}
	if slices.Contains(mutators, method.Name) {
		in.change(method.X, receiver, changed)
	}
	return result
}

func (m *starlarkRunner) dictCertain(call *build.CallExpr, in starlarkScope) starlarkValue {
	given, rest := starlarkValue{keys: make(map[string]starlarkValue)}, starlarkValue{keys: make(map[string]starlarkValue)}
	for _, arg := range call.List {
		if key, value := keyword(arg); key != "" {
			given = given.with(key, m.eval(value, in))
			continue
		}
		if star, ok := arg.(*build.UnaryExpr); ok {
			arg = star.X
		}
		rest = rest.updated(m.eval(arg, in))
	}
	return rest.updated(given)
}

func (m *starlarkRunner) writtenOnce(name string, in starlarkScope) starlarkValue {
	value := in.vars[name]
	if !value.list && value.keys == nil {
		if _, literal := value.single(); literal || value.null || value.truth() == truthNo {
			return value
		}
		return unreadValue
	}
	written, changes := in.file.assigns[name], 0
	for _, stmt := range in.file.stmts {
		switch s := stmt.(type) {
		case *build.AssignExpr:
			if slices.Contains(idents(s.LHS), name) {
				changes++
			}
		case *build.CallExpr:
			if rootName(s.X) == name {
				changes++
			}
		}
	}
	if written == nil || changes != 1 {
		return unreadValue
	}
	return m.value(written, in)
}
