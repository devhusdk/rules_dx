package common

import (
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/buildtools/build"
)

type truth int

const (
	truthUnknown truth = iota
	truthYes
	truthNo
)

func (t truth) negate() truth {
	switch t {
	case truthYes:
		return truthNo
	case truthNo:
		return truthYes
	case truthUnknown:
	}
	return truthUnknown
}

func truthOf(holds bool) truth {
	if holds {
		return truthYes
	}
	return truthNo
}

type starlarkValue struct {
	items  []string
	list   bool
	null   bool
	varies bool
	unread bool
	keys   map[string]starlarkValue
	open   bool
	loose  bool
	number *bounds
}

var unreadValue = starlarkValue{unread: true, open: true}

func starlarkString(items ...string) starlarkValue { return starlarkValue{items: items} }

func (v starlarkValue) unreadable() starlarkValue {
	v.unread, v.open = true, true
	return v
}

func (v starlarkValue) truth() truth {
	switch {
	case v.varies:
		return truthUnknown
	case v.list && len(v.items) > 0, len(v.keys) > 0:
		return truthYes
	case v.unread || v.open:
		return truthUnknown
	case !v.list && slices.Contains(v.items, "") && len(v.items) > 1:
		return truthUnknown
	}
	return truthOf(len(v.items) > 0 && v.items[0] != "")
}

func (v starlarkValue) join(other starlarkValue) starlarkValue {
	joined := starlarkValue{
		items:  slices.Clone(v.items),
		list:   v.list || other.list,
		null:   v.null && other.null,
		varies: v.varies || other.varies,
		unread: v.unread || other.unread,
		open:   v.open || other.open,
		loose:  v.loose || other.loose,
	}
	for _, item := range other.items {
		if slices.Contains(joined.items, item) {
			joined.loose = true
			continue
		}
		joined.items = append(joined.items, item)
	}
	if v.keys != nil || other.keys != nil {
		joined.keys = maps.Clone(v.keys)
		if joined.keys == nil {
			joined.keys = make(map[string]starlarkValue)
		}
		for key, value := range other.keys {
			if old, ok := joined.keys[key]; ok {
				value = old.join(value)
			}
			joined.keys[key] = value
		}
	}
	return joined
}

func (v starlarkValue) or(other starlarkValue) starlarkValue {
	either := v.join(other)
	either.varies = either.varies || v.null != other.null || v.truth() != other.truth()
	for key, value := range either.keys {
		_, left := v.keys[key]
		if _, right := other.keys[key]; left != right {
			value.varies = true
			either.keys[key] = value
		}
	}
	return either
}

func (v starlarkValue) with(key string, value starlarkValue) starlarkValue {
	v.keys = maps.Clone(v.keys)
	if v.keys == nil {
		v.keys = make(map[string]starlarkValue)
	}
	v.keys[key] = value
	return v
}

func (v starlarkValue) without(key string) starlarkValue {
	v.keys = maps.Clone(v.keys)
	delete(v.keys, key)
	return v
}

func (v starlarkValue) overlaid(other starlarkValue) starlarkValue {
	for key, value := range other.keys {
		v = v.with(key, value)
	}
	v.unread, v.open = v.unread || other.unread, v.open || other.open
	return v
}

func (v starlarkValue) key(name string) (value starlarkValue, found bool) {
	if value, found = v.keys[name]; found {
		return value, true
	}
	return unreadValue, v.open || v.unread
}

func (v starlarkValue) branches() starlarkValue {
	if v.unread {
		return unreadValue
	}
	joined := starlarkValue{list: true}
	for _, key := range slices.Sorted(maps.Keys(v.keys)) {
		joined = joined.join(v.keys[key])
	}
	return joined
}

func (v starlarkValue) asList() starlarkValue {
	v.list = true
	return v
}

func (v starlarkValue) element() starlarkValue {
	return starlarkValue{items: v.items, unread: v.unread, open: v.unread}
}

func concat(x, y starlarkValue) starlarkValue {
	if x.list || y.list || x.keys != nil || y.keys != nil {
		return x.join(y).asList()
	}
	out := starlarkValue{unread: x.unread || y.unread}
	if out.unread {
		return unreadValue
	}
	for _, left := range x.items {
		for _, right := range y.items {
			out.items = append(out.items, left+right)
		}
	}
	return out
}

type starlarkScope struct {
	file   *starlarkFile
	vars   map[string]starlarkValue
	top    bool
	depth  int
	unsure bool
}

func (s starlarkScope) child() starlarkScope {
	s.vars = maps.Clone(s.vars)
	return s
}

func (s starlarkScope) join(other starlarkScope) {
	for name, value := range other.vars {
		if old, ok := s.vars[name]; ok {
			value = old.or(value)
		}
		s.vars[name] = value
	}
}

type ending int

const (
	runsOn ending = iota
	mayEnd
	ends
	fails
)

func (e ending) done() bool { return e == ends || e == fails }

type starlarkRunner struct {
	starlarkReader
	onCall  func(call *build.CallExpr, in starlarkScope)
	certain bool
	reads   map[*build.CallExpr]starlarkValue
}

func newStarlarkRunner(reader starlarkReader, onCall func(*build.CallExpr, starlarkScope)) *starlarkRunner {
	return &starlarkRunner{starlarkReader: reader, onCall: onCall, reads: make(map[*build.CallExpr]starlarkValue)}
}

func (m *starlarkRunner) run(stmts []build.Expr, in starlarkScope) ending {
	result := runsOn
	for _, stmt := range stmts {
		end := runsOn
		switch s := stmt.(type) {
		case *build.LoadStmt:
		case *build.DefStmt:
			if !in.top {
				in.vars[s.Name] = unreadValue
			}
		case *build.AssignExpr:
			m.visit(s.RHS, in)
			m.assign(s, in)
		case *build.ReturnStmt:
			if s.Result != nil {
				m.visit(s.Result, in)
			}
			end = ends
		case *build.IfStmt:
			end = m.branch(s, in)
		case *build.ForStmt:
			end = m.loop(s, in)
		case *build.BranchStmt:
			if m.certain && s.Token != "pass" {
				end = ends
			}
		case *build.CallExpr:
			m.visit(s, in)
			if in.file.builtin(s, "fail") {
				end = fails
			}
		default:
			m.visit(s, in)
		}
		switch {
		case end.done() && result == mayEnd:
			return ends
		case end.done():
			return end
		case end == mayEnd:
			result, in.unsure = mayEnd, true
		}
	}
	return result
}

func (m *starlarkRunner) branch(s *build.IfStmt, in starlarkScope) ending {
	m.visit(s.Cond, in)
	return m.fork(m.truth(s.Cond, in), in,
		func(in starlarkScope) ending { return m.run(s.True, in) },
		func(in starlarkScope) ending { return m.run(s.False, in) })
}

func (m *starlarkRunner) fork(holds truth, in starlarkScope, yes, no func(starlarkScope) ending) ending {
	switch holds {
	case truthYes:
		return yes(in)
	case truthNo:
		return no(in)
	case truthUnknown:
	}
	then, otherwise := in.child(), in.child()
	then.unsure, otherwise.unsure = true, true
	first, second := yes(then), no(otherwise)
	if first.done() && second.done() {
		return min(first, second)
	}
	clear(in.vars)
	switch {
	case first.done():
		maps.Copy(in.vars, otherwise.vars)
	case second.done():
		maps.Copy(in.vars, then.vars)
	default:
		maps.Copy(in.vars, then.vars)
		if m.certain {
			in.keepShared(otherwise)
		} else {
			in.join(otherwise)
		}
	}
	switch {
	case first == fails:
		return second
	case second == fails:
		return first
	case first.done() || second.done():
		return mayEnd
	}
	return max(first, second)
}

func (m *starlarkRunner) loop(s *build.ForStmt, in starlarkScope) ending {
	m.visit(s.X, in)
	if m.certain {
		return m.loopCertain(s, in)
	}
	body := in.child()
	for _, stmt := range s.Body {
		build.Walk(stmt, func(e build.Expr, _ []build.Expr) {
			if assign, ok := e.(*build.AssignExpr); ok && assign.Op == "=" {
				if name, single := assign.LHS.(*build.Ident); single {
					if old, bound := body.vars[name.Name]; bound {
						body.vars[name.Name] = old.unreadable()
					}
				}
			}
		})
	}
	m.bindLoop(s.Vars, s.X, in, body)
	m.run(s.Body, body)
	in.join(body)
	return runsOn
}

func (m *starlarkRunner) bindLoop(vars, over build.Expr, in, body starlarkScope) {
	if name, single := vars.(*build.Ident); single {
		body.vars[name.Name] = unreadValue
		if value := m.eval(over, in); value.list {
			body.vars[name.Name] = value.element()
		}
		return
	}
	for _, name := range idents(vars) {
		body.vars[name] = unreadValue
	}
}

func (m *starlarkRunner) assign(s *build.AssignExpr, in starlarkScope) {
	switch target := s.LHS.(type) {
	case *build.Ident:
		value := m.eval(s.RHS, in)
		switch s.Op {
		case "=":
		case "+=":
			value = concat(m.lookup(target.Name, in), value)
		default:
			value = unreadValue
		}
		in.vars[target.Name] = value
	case *build.IndexExpr:
		name, named := target.X.(*build.Ident)
		if !named {
			if _, bound := in.vars[rootName(target)]; m.certain && bound {
				in.vars[rootName(target)] = unreadValue
			}
			return
		}
		key, literal := m.eval(target.Y, in).single()
		old := m.lookup(name.Name, in)
		if !literal && m.certain {
			in.vars[name.Name] = unreadValue
			return
		}
		if !literal {
			in.vars[name.Name] = old.unreadable()
			return
		}
		value := m.eval(s.RHS, in)
		if s.Op != "=" {
			written, _ := old.key(key)
			value = concat(written, value)
		}
		in.vars[name.Name] = old.with(key, value)
	default:
		for _, name := range idents(target) {
			in.vars[name] = unreadValue
		}
	}
}

func (v starlarkValue) single() (string, bool) {
	if v.list || v.unread || len(v.items) != 1 {
		return "", false
	}
	return v.items[0], true
}

func (m *starlarkRunner) visit(expr build.Expr, in starlarkScope) {
	if m.certain && m.visitCertain(expr, in) {
		return
	}
	switch e := expr.(type) {
	case nil, *build.LambdaExpr:
		return
	case *build.Comprehension:
		m.visit(e.Body, m.comprehension(e, in))
		return
	case *build.CallExpr:
		m.onCall(e, in)
	}
	m.visitParts(expr, in)
	if call, ok := expr.(*build.CallExpr); ok {
		m.mutate(call, in)
	}
}

func (m *starlarkRunner) visitParts(expr build.Expr, in starlarkScope) {
	build.WalkOnce(expr, func(x *build.Expr) {
		if assign, argument := (*x).(*build.AssignExpr); argument {
			m.visit(assign.RHS, in)
			return
		}
		m.visit(*x, in)
	})
}

func (m *starlarkRunner) comprehension(e *build.Comprehension, in starlarkScope) starlarkScope {
	inner := in.child()
	for _, clause := range e.Clauses {
		if loop, ok := clause.(*build.ForClause); ok {
			m.visit(loop.X, inner)
			m.bindLoop(loop.Vars, loop.X, inner, inner)
		}
	}
	return inner
}

func (m *starlarkRunner) mutate(call *build.CallExpr, in starlarkScope) {
	method, ok := call.X.(*build.DotExpr)
	if !ok {
		return
	}
	if m.certain {
		m.mutateCertain(method, call, in)
		return
	}
	target, ok := method.X.(*build.Ident)
	if !ok {
		return
	}
	old, bound := in.vars[target.Name]
	if !bound {
		return
	}
	switch method.Name {
	case "append", "extend":
		if len(call.List) == 1 {
			old = concat(old, m.eval(call.List[0], in).asList())
		}
	case "update":
		old = old.overlaid(m.dict(call, in))
	case "pop", "setdefault":
		if len(call.List) == 0 {
			old = old.unreadable()
			break
		}
		key, literal := m.eval(call.List[0], in).single()
		switch {
		case !literal:
			old = old.unreadable()
		case method.Name == "pop":
			old = old.without(key)
		default:
			old = old.with(key, m.method(method, call, in))
		}
	case "clear", "insert", "popitem", "remove":
		old = old.unreadable()
	default:
		return
	}
	in.vars[target.Name] = old
}

func (m *starlarkRunner) lookup(name string, in starlarkScope) starlarkValue {
	if value, ok := in.vars[name]; ok {
		if m.certain && in.top && in.depth == 0 && (value.unread || value.open || value.varies) {
			return unreadValue
		}
		return value
	}
	if in.depth >= maxMacroDepth {
		return unreadValue
	}
	if !in.top {
		if value, ok := m.globals(in.file, in.depth+1)[name]; ok {
			return value
		}
	}
	symbol, ok := in.file.loads[name]
	if !ok || m.external(symbol.from) {
		return unreadValue
	}
	from := m.load(symbol.from)
	if from == nil {
		return unreadValue
	}
	return m.lookup(symbol.name, starlarkScope{file: from, depth: in.depth + 1})
}

func (m *starlarkRunner) globals(file *starlarkFile, depth int) map[string]starlarkValue {
	cache := "starlark globals"
	if m.certain {
		cache = "certain starlark globals"
	}
	return Cached(m.args.Config, cache, path.Join(file.pkg, file.name), func() map[string]starlarkValue {
		scope := starlarkScope{file: file, vars: make(map[string]starlarkValue), top: true, depth: depth}
		quiet := newStarlarkRunner(m.starlarkReader, func(*build.CallExpr, starlarkScope) {})
		quiet.certain = m.certain
		quiet.run(file.stmts, scope)
		return scope.vars
	})
}

func (m *starlarkRunner) truth(expr build.Expr, in starlarkScope) truth {
	switch e := expr.(type) {
	case *build.ParenExpr:
		return m.truth(e.X, in)
	case *build.UnaryExpr:
		if e.Op == "not" {
			return m.truth(e.X, in).negate()
		}
	case *build.BinaryExpr:
		switch e.Op {
		case "and", "or":
			decisive := truthOf(e.Op == "or")
			left, right := m.truth(e.X, in), m.truth(e.Y, in)
			switch {
			case left == decisive || right == decisive:
				return decisive
			case left == truthUnknown || right == truthUnknown:
				return truthUnknown
			}
			return decisive.negate()
		case "<", "<=", ">", ">=":
			left, right := m.eval(e.X, in), m.eval(e.Y, in)
			if left.number == nil || right.number == nil {
				return truthUnknown
			}
			return left.number.compare(e.Op, *right.number)
		case "==", "!=":
			left, right := m.eval(e.X, in), m.eval(e.Y, in)
			if left.number != nil && right.number != nil {
				return left.number.compare(e.Op, *right.number)
			}
			same := sameValue(left, right)
			if e.Op == "!=" {
				return same.negate()
			}
			return same
		case "in", "not in":
			holds := contains(m.eval(e.Y, in), m.eval(e.X, in))
			if e.Op == "not in" {
				return holds.negate()
			}
			return holds
		}
	}
	value := m.eval(expr, in)
	if m.certain {
		return value.certainTruth()
	}
	return value.truth()
}

func sameValue(x, y starlarkValue) truth {
	if x.varies || y.varies || x.unread || y.unread || x.open || y.open || x.keys != nil || y.keys != nil {
		return truthUnknown
	}
	if x.null || y.null {
		return truthOf(x.null && y.null)
	}
	left, leftOK := x.single()
	right, rightOK := y.single()
	if leftOK && rightOK {
		return truthOf(left == right)
	}
	return truthUnknown
}

func contains(whole, part starlarkValue) truth {
	item, ok := part.single()
	if !ok || !whole.list && whole.keys == nil {
		return truthUnknown
	}
	if value, found := whole.keys[item]; found && !value.varies {
		return truthYes
	} else if found {
		return truthUnknown
	}
	if whole.unread || whole.open || slices.Contains(whole.items, item) {
		return truthUnknown
	}
	return truthNo
}

func boolValue(t truth) starlarkValue {
	switch t {
	case truthYes:
		return starlarkString("True")
	case truthNo:
		return starlarkValue{}
	case truthUnknown:
	}
	return unreadValue
}

func (m *starlarkRunner) eval(expr build.Expr, in starlarkScope) starlarkValue {
	if m.certain {
		if value, known := m.evalCertain(expr, in); known {
			return value
		}
	}
	switch e := expr.(type) {
	case *build.StringExpr:
		return starlarkString(e.Value)
	case *build.Ident:
		switch e.Name {
		case "None":
			return starlarkValue{null: true}
		case "True":
			return boolValue(truthYes)
		case "False":
			return boolValue(truthNo)
		}
		return m.lookup(e.Name, in)
	case *build.ParenExpr:
		return m.eval(e.X, in)
	case *build.ListExpr:
		return m.items(e.List, in)
	case *build.TupleExpr:
		return m.items(e.List, in)
	case *build.SetExpr:
		return m.items(e.List, in)
	case *build.DictExpr:
		return m.dictLiteral(e, in)
	case *build.UnaryExpr:
		if e.Op == "not" {
			return boolValue(m.truth(e, in))
		}
	case *build.ConditionalExpr:
		return m.either(m.truth(e.Test, in), e.Then, e.Else, in)
	case *build.BinaryExpr:
		return m.binary(e, in)
	case *build.CallExpr:
		return m.evalCall(e, in)
	case *build.IndexExpr:
		whole := m.eval(e.X, in)
		if key, literal := m.eval(e.Y, in).single(); literal {
			if value, found := whole.key(key); found {
				return value
			}
		}
		return whole.element().unreadable()
	case *build.SliceExpr:
		return m.eval(e.X, in).unreadable()
	case *build.Comprehension:
		inner := m.comprehension(e, in)
		if _, dict := e.Body.(*build.KeyValueExpr); dict {
			return unreadValue
		}
		value := m.eval(e.Body, inner).asList()
		for _, clause := range e.Clauses {
			if condition, ok := clause.(*build.IfClause); ok && m.truth(condition.Cond, inner) != truthYes {
				value = value.unreadable()
			}
		}
		return value
	}
	return unreadValue
}

func (m *starlarkRunner) either(holds truth, then, otherwise build.Expr, in starlarkScope) starlarkValue {
	switch holds {
	case truthYes:
		return m.eval(then, in)
	case truthNo:
		return m.eval(otherwise, in)
	case truthUnknown:
	}
	first, second := m.eval(then, in), m.eval(otherwise, in)
	if m.certain {
		return first.shared(second)
	}
	return first.or(second)
}

func (m *starlarkRunner) items(exprs []build.Expr, in starlarkScope) starlarkValue {
	out := starlarkValue{list: true}
	for _, item := range exprs {
		value := m.eval(item, in)
		if m.certain {
			value = value.asElement()
		}
		out = out.join(value)
	}
	return out.asList()
}

func (m *starlarkRunner) dictLiteral(e *build.DictExpr, in starlarkScope) starlarkValue {
	out := starlarkValue{keys: make(map[string]starlarkValue)}
	for _, kv := range e.List {
		value := m.eval(kv.Value, in)
		if key, literal := m.eval(kv.Key, in).single(); literal {
			out.keys[key] = value
			continue
		}
		out.keys["\x00"], out.open = out.keys["\x00"].join(value), true
	}
	return out
}

func (m *starlarkRunner) dict(call *build.CallExpr, in starlarkScope) starlarkValue {
	if m.certain {
		return m.dictCertain(call, in)
	}
	out := starlarkValue{keys: make(map[string]starlarkValue)}
	for _, arg := range call.List {
		if key, value := keyword(arg); key != "" {
			out = out.with(key, m.eval(value, in))
			continue
		}
		if star, ok := arg.(*build.UnaryExpr); ok {
			arg = star.X
		}
		out = out.overlaid(m.eval(arg, in))
	}
	return out
}

func (m *starlarkRunner) binary(e *build.BinaryExpr, in starlarkScope) starlarkValue {
	switch e.Op {
	case "+":
		return m.glued(m.eval(e.X, in), m.eval(e.Y, in))
	case "|":
		if m.certain {
			return overlaidCertain(m.eval(e.X, in), m.eval(e.Y, in))
		}
		return m.eval(e.X, in).overlaid(m.eval(e.Y, in))
	case "or":
		return m.either(m.truth(e.X, in), e.X, e.Y, in)
	case "and":
		return m.either(m.truth(e.X, in), e.Y, e.X, in)
	case "%":
		values := []build.Expr{e.Y}
		if tuple, ok := e.Y.(*build.TupleExpr); ok {
			values = tuple.List
		}
		return m.fill(m.eval(e.X, in), "%s", values, in)
	case "==", "!=", "<", "<=", ">", ">=", "in", "not in":
		return boolValue(m.truth(e, in))
	}
	return unreadValue
}

func (m *starlarkRunner) fill(templates starlarkValue, verb string, values []build.Expr, in starlarkScope) starlarkValue {
	if templates.unread {
		return unreadValue
	}
	var out []string
	for _, template := range templates.items {
		pieces := strings.Split(template, verb)
		if len(pieces) != len(values)+1 {
			return unreadValue
		}
		filled := starlarkString(pieces[0])
		for i, value := range values {
			argument := m.eval(value, in)
			if argument.list || argument.keys != nil {
				return unreadValue
			}
			filled = m.glued(m.glued(filled, argument), starlarkString(pieces[i+1]))
		}
		if filled.unread || slices.ContainsFunc(filled.items, func(item string) bool { return strings.ContainsAny(item, "%{}") }) {
			return unreadValue
		}
		out = append(out, filled.items...)
	}
	return starlarkString(out...)
}

func (m *starlarkRunner) evalCall(call *build.CallExpr, in starlarkScope) starlarkValue {
	if method, ok := call.X.(*build.DotExpr); ok {
		if owner, native := method.X.(*build.Ident); !native || owner.Name != "native" {
			if !IsSelect(call) {
				return m.method(method, call, in)
			}
		}
	}
	switch {
	case callsNamed(call, "glob"):
		return m.glob(call, in)
	case IsSelect(call) && len(call.List) > 0:
		return m.eval(call.List[0], in).branches()
	case callsNamed(call, "package_name"):
		return starlarkString(m.args.Rel)
	case callsNamed(call, "package_relative_label") && len(call.List) == 1:
		return m.eval(call.List[0], in)
	case in.file.builtin(call, "Label") && len(call.List) == 1:
		return m.label(call.List[0], in)
	case in.file.builtin(call, "dict"):
		return m.dict(call, in)
	case in.file.builtin(call, "str") && len(call.List) == 1:
		if value := m.eval(call.List[0], in); !value.list && value.keys == nil {
			return value
		}
		return unreadValue
	case len(call.List) == 0:
		return unreadValue
	case slices.ContainsFunc([]string{"list", "sorted", "tuple", "set", "depset", "reversed"}, func(name string) bool { return in.file.builtin(call, name) }):
		return m.eval(call.List[0], in).asList()
	}
	out := unreadValue
	if m.certain {
		return out
	}
	for _, arg := range call.List {
		if key, value := keyword(arg); key == "" {
			out.items = append(out.items, m.eval(value, in).items...)
		}
	}
	return out
}

func (m *starlarkRunner) label(arg build.Expr, in starlarkScope) starlarkValue {
	value := m.eval(arg, in)
	written, literal := value.single()
	if !literal {
		return unreadValue
	}
	parsed, err := label.Parse(written)
	if err != nil {
		return unreadValue
	}
	return starlarkString(parsed.Abs("", in.file.pkg).String())
}

func (m *starlarkRunner) method(method *build.DotExpr, call *build.CallExpr, in starlarkScope) starlarkValue {
	switch method.Name {
	case "format":
		if !slices.ContainsFunc(call.List, func(arg build.Expr) bool {
			key, _ := keyword(arg)
			return key != ""
		}) {
			return m.fill(m.eval(method.X, in), "{}", call.List, in)
		}
	case "get", "pop", "setdefault":
		if len(call.List) == 0 {
			break
		}
		key, literal := m.eval(call.List[0], in).single()
		if !literal {
			break
		}
		if value, found := m.eval(method.X, in).key(key); found {
			return value
		}
		if len(call.List) > 1 {
			return m.eval(call.List[1], in)
		}
		return starlarkValue{null: true}
	case "keys":
		whole := m.eval(method.X, in)
		return starlarkValue{items: slices.Sorted(maps.Keys(whole.keys)), list: true, unread: whole.open || whole.unread, open: whole.open || whole.unread}
	case "values":
		whole := m.eval(method.X, in)
		values := whole.branches()
		if whole.open {
			values = values.unreadable()
		}
		return values
	}
	return unreadValue
}

func (m *starlarkRunner) glob(call *build.CallExpr, in starlarkScope) starlarkValue {
	var patterns [2]starlarkValue
	for i, arg := range call.List {
		key, value := keyword(arg)
		if key == "" && i < len(patterns) {
			key = []string{"include", "exclude"}[i]
		}
		switch key {
		case "include":
			patterns[0] = m.eval(value, in)
		case "exclude":
			patterns[1] = m.eval(value, in)
		}
	}
	if m.certain && patterns[1].unread {
		return unreadValue.asList()
	}
	files := globFiles(m.args.File, call, globCall{include: patterns[0].items, exclude: patterns[1].items})
	return starlarkValue{items: files, list: true, unread: patterns[0].unread || patterns[1].unread}
}
