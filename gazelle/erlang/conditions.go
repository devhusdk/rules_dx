package erlang

import (
	"maps"
	"path/filepath"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

type truth int

const (
	off truth = iota
	unknown
	on
)

func (t truth) not() truth        { return on - t }
func (t truth) and(u truth) truth { return min(t, u) }
func (t truth) or(u truth) truth  { return max(t, u) }

var predefined = map[string]truth{
	"MACHINE": on, "BEAM": on, "OTP_RELEASE": on, "FILE": on, "LINE": on, "FEATURE_AVAILABLE": on, "FEATURE_ENABLED": on,
	"MODULE": unknown, "MODULE_STRING": unknown, "BASE_MODULE": unknown, "BASE_MODULE_STRING": unknown,
	"FUNCTION_NAME": unknown, "FUNCTION_ARITY": unknown,
}

type macros struct {
	named map[string]truth
	rest  truth
}

func (m macros) with(name string, value truth) macros {
	named := maps.Clone(m.named)
	if named == nil {
		named = map[string]truth{}
	}
	named[name] = value
	return macros{named, m.rest}
}

func (m macros) get(name string) truth {
	if value, ok := predefined[name]; ok {
		return value
	}
	if value, ok := m.named[name]; ok {
		return value
	}
	return m.rest
}

type directive struct {
	kind, name string
	refs       Refs
}

type unit struct {
	directives []directive
	readable   bool
}

func parseUnit(content []byte) unit {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return unit{}
	}
	u := unit{readable: !tree.HasError}
	var open []bool
	for _, n := range tree.Root.Children() {
		d := directive{kind: tree.Type(n), refs: collectRefs(tree, n)}
		switch d.kind {
		case "pp_define":
			if lhs := tree.FirstChild(n, "macro_lhs"); lhs != nil {
				d.name = macroName(tree, lhs)
			}
		case "pp_undef":
			d.name = macroName(tree, n)
		case "pp_ifdef", "pp_ifndef":
			d.name = macroName(tree, n)
			open = append(open, false)
		case "pp_if":
			open = append(open, false)
		case "pp_else", "pp_elif":
			if len(open) == 0 || open[len(open)-1] {
				u.readable = false
				break
			}
			open[len(open)-1] = d.kind == "pp_else"
		case "pp_endif":
			if len(open) == 0 {
				u.readable = false
				break
			}
			open = open[:len(open)-1]
		}
		u.directives = append(u.directives, d)
	}
	u.readable = u.readable && len(open) == 0
	return u
}

func macroName(tree *treesitter.Tree, n *treesitter.Node) string {
	for _, c := range n.Children() {
		if kind := tree.Type(c); kind == "atom" || kind == "var" {
			return atomText(tree.Text(c))
		}
	}
	return ""
}

type branch struct{ outer, taken truth }

type evaluation struct {
	macros  macros
	include func(name string, active truth)
	found   []Refs
	silent  bool
	sure    bool
}

func (e *evaluation) keep(refs Refs, active truth) {
	if !e.silent && (active == on || !e.sure) {
		e.found = append(e.found, refs)
	}
}

func (e *evaluation) forget() { e.macros = macros{rest: unknown} }

func (e *evaluation) set(name string, to, active truth) {
	if active == unknown && e.macros.get(name) != to {
		to = unknown
	}
	e.macros = e.macros.with(name, to)
}

func (e *evaluation) run(u unit, active truth) {
	if !u.readable {
		e.forget()
		for _, d := range u.directives {
			e.keep(d.refs, unknown)
		}
		return
	}
	var open []branch
	enter := func(condition truth) {
		last := &open[len(open)-1]
		active = last.outer.and(condition).and(last.taken.not())
		last.taken = last.taken.or(condition)
	}
	for _, d := range u.directives {
		switch d.kind {
		case "pp_ifdef", "pp_ifndef", "pp_if":
			open = append(open, branch{outer: active})
			switch d.kind {
			case "pp_ifdef":
				enter(e.macros.get(d.name))
			case "pp_ifndef":
				enter(e.macros.get(d.name).not())
			default:
				enter(unknown)
			}
			continue
		case "pp_elif":
			enter(unknown)
			continue
		case "pp_else":
			enter(on)
			continue
		case "pp_endif":
			active = open[len(open)-1].outer
			open = open[:len(open)-1]
			continue
		}
		if active == off {
			continue
		}
		e.keep(d.refs, active)
		switch d.kind {
		case "pp_define":
			e.set(d.name, on, active)
		case "pp_undef":
			e.set(d.name, off, active)
		case "pp_include", "pp_include_lib":
			headers := slices.Concat(d.refs.Includes, d.refs.IncludeLibs)
			if len(headers) != 1 {
				e.forget()
				continue
			}
			e.include(headers[0], active)
		}
	}
}

type reader struct {
	root  string
	units map[string]unit
	sure  bool
}

func newReader(root string) *reader { return &reader{root: root, units: map[string]unit{}} }

func (r *reader) unit(file string) (unit, error) {
	if u, ok := r.units[file]; ok {
		return u, nil
	}
	content, err := common.ReadSource(filepath.Join(r.root, filepath.FromSlash(file)))
	if err != nil {
		return unit{}, err
	}
	u := parseUnit(content)
	r.units[file] = u
	return u, nil
}

func (r *reader) refs(file string, own headerLookup, options macros) (Refs, error) {
	if !IsErlSource(file) {
		options.rest = unknown
	}
	u, err := r.unit(file)
	if err != nil {
		return Refs{}, err
	}
	e := &evaluation{macros: options, sure: r.sure}
	chain := []string{file}
	e.include = func(name string, active truth) {
		headers := own(chain[len(chain)-1], name)
		if len(headers) != 1 || slices.Contains(chain, headers[0]) {
			e.forget()
			return
		}
		header, headerErr := r.unit(headers[0])
		if headerErr != nil {
			err = headerErr
			return
		}
		outer, silent := chain, e.silent
		chain, e.silent = append(slices.Clone(chain), headers[0]), true
		e.run(header, active)
		chain, e.silent = outer, silent
	}
	e.run(u, on)
	return mergeRefs(e.found...), err
}

func (r *reader) scan(files []string, own headerLookup, options macros) (Refs, error) {
	var found []Refs
	for _, file := range files {
		refs, err := r.refs(file, own, options)
		if err != nil {
			return Refs{}, err
		}
		refs.IncludeLibs = slices.DeleteFunc(refs.IncludeLibs, func(lib string) bool { return len(own(file, lib)) > 0 })
		found = append(found, refs)
	}
	return mergeRefs(found...), nil
}

func (r *reader) scanApp(files []string, own headerLookup, options macros) (refs Refs, testOnly map[string]bool, err error) {
	plain, err := r.scan(files, own, options)
	if err != nil {
		return Refs{}, nil, err
	}
	tested, err := r.scan(files, own, options.with(testMacro, on))
	if err != nil {
		return Refs{}, nil, err
	}
	testOnly = make(map[string]bool)
	for _, m := range tested.Modules {
		testOnly[m] = !slices.Contains(plain.Modules, m) && !slices.Contains(tested.Transforms, m)
	}
	return mergeRefs(plain, tested), testOnly, nil
}
