package common

import (
	"cmp"
	"fmt"
	"maps"
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/buildtools/build"
)

func (f *ownerFinder) declaredNames(macro ownerSymbol, name string) []string {
	in := starlarkScope{file: macro.file, vars: make(map[string]starlarkValue), depth: 1}
	for _, param := range parameters(macro.def) {
		in.vars[param] = unreadValue
		if param == "name" {
			in.vars[param] = starlarkString(name)
		}
	}
	found := make(map[string]bool)
	f.collectNames(macro, in, found)
	delete(found, name)
	return slices.Sorted(maps.Keys(found))
}

func (f *ownerFinder) collectNames(macro ownerSymbol, in starlarkScope, found map[string]bool) {
	if in.depth > maxMacroDepth {
		return
	}
	for _, local := range localNames(macro.def) {
		in.vars[local] = unreadValue
	}
	for _, call := range directCalls(macro.def) {
		if fn, plain := call.X.(*build.Ident); plain {
			if _, local := in.vars[fn.Name]; local {
				continue
			}
		}
		callee, target := f.namedCall(call, macro.file)
		if callee.class == localMacro {
			f.collectNames(callee, f.bind(call, callee, in), found)
			continue
		}
		written := writtenName(call)
		if !target || written == nil || !joinsName(written, in) {
			continue
		}
		if declared, readable := f.eval(written, in).single(); readable {
			found[declared] = true
		}
	}
}

func directCalls(def *build.DefStmt) (calls []*build.CallExpr) {
	for _, stmt := range def.Body {
		result, last := stmt.(*build.ReturnStmt)
		if last {
			stmt = result.Result
		} else if returns(stmt) {
			return calls
		}
		if call, direct := stmt.(*build.CallExpr); direct {
			calls = append(calls, call)
		}
		if last {
			return calls
		}
	}
	return calls
}

func writtenName(call *build.CallExpr) build.Expr {
	for _, arg := range call.List {
		if key, value := keyword(arg); key == "name" {
			return value
		}
	}
	return nil
}

func (f *ownerFinder) namedCall(call *build.CallExpr, in *starlarkFile) (callee ownerSymbol, target bool) {
	switch fn := call.X.(type) {
	case *build.DotExpr:
		owner := As[*build.Ident](fn.X)
		return ownerSymbol{}, owner != nil && owner.Name == "native" && fn.Name != "existing_rule"
	case *build.Ident:
		callee = f.definition(fn.Name, in, false)
		_, loaded := in.loads[fn.Name]
		_, assigned := in.assigns[fn.Name]
		return callee, callee.class != unreadableCall && (callee.class != notOwner || loaded || assigned)
	}
	return ownerSymbol{}, false
}

func (f *ownerFinder) writtenCall(stmt build.Expr, in starlarkScope) (macro ownerSymbol, name string) {
	call, ok := stmt.(*build.CallExpr)
	if !ok {
		return ownerSymbol{}, ""
	}
	macro, mapped := f.mappedWrapper(call, in)
	if !mapped && len(call.List) > 0 {
		macro, mapped = f.mappedWrapper(&build.CallExpr{X: call.List[0]}, in)
	}
	if !mapped {
		return ownerSymbol{}, ""
	}
	name, _ = f.eval(writtenName(call), in).single()
	return macro, name
}

type nameHolders struct{ targets, macros map[string]string }

func (h nameHolders) add(holder, remedy, name string, declared []string) {
	remedy += ", or change the name in the macro"
	h.targets[name] = cmp.Or(h.targets[name], holder+" has that name; "+remedy)
	for _, also := range declared {
		h.macros[also] = cmp.Or(h.macros[also], holder+" also declares that name; "+remedy)
	}
}

func (h nameHolders) blocks(macro ownerSymbol, name string, declared []string) string {
	if holder := h.macros[name]; holder != "" {
		return holder
	}
	for _, also := range declared {
		if holder := cmp.Or(h.macros[also], h.targets[also]); holder != "" {
			return fmt.Sprintf("%s %q also declares %q, and %s", macro.kind, name, also, holder)
		}
	}
	return ""
}

func (f *ownerFinder) writtenHolders(removed []*rule.Rule) nameHolders {
	holders := nameHolders{make(map[string]string), make(map[string]string)}
	file := f.args.File
	if file == nil {
		return holders
	}
	const remedy = "rename or delete it to get the target"
	goes := func(name string) bool {
		return slices.ContainsFunc(removed, func(r *rule.Rule) bool { return r.Name() == name })
	}
	in := starlarkScope{file: newStarlarkFile(f.args.Rel, file.File), vars: make(map[string]starlarkValue), top: true}
	in.file.followWorkspaces(f.args.Config)
	for _, stmt := range file.File.Stmt {
		if macro, name := f.writtenCall(stmt, in); name != "" && !goes(name) {
			holders.add(fmt.Sprintf("existing %s %q in %s", macro.kind, name, fileBuildPath(file)), remedy, name, f.declaredNames(macro, name))
		}
	}
	for _, r := range file.Rules {
		if !goes(r.Name()) {
			holders.add(fmt.Sprintf("existing %s %q in %s", r.Kind(), r.Name(), fileBuildPath(file)), remedy, r.Name(), nil)
		}
	}
	return holders
}

func WithoutMacroNames(args language.GenerateArgs, languageName string, result language.GenerateResult) language.GenerateResult {
	if args.Config == nil || !args.Config.MapsKinds || len(result.Gen) == 0 {
		return result
	}
	args.OtherEmpty = slices.Concat(args.OtherEmpty, result.Empty)
	removed := RemovedRules(args)
	kinds := registeredKinds()
	f := newOwnerFinder(args, kinds)
	f.mapped = true
	holders := f.writtenHolders(removed)
	var written []*rule.Rule
	if args.File != nil {
		written = slices.DeleteFunc(slices.Clone(args.File.Rules), func(r *rule.Rule) bool { return slices.Contains(removed, r) })
	}
	existing := func(r *rule.Rule) (old *rule.Rule, stays bool) {
		old, err := merger.Match(written, r, kinds[r.Kind()], args.Config.AliasMap)
		return old, err != nil || old != nil
	}
	stays := func(r *rule.Rule) bool {
		_, found := existing(r)
		return found
	}
	declares := func(r *rule.Rule) (macro ownerSymbol, declared []string) {
		if to, mapped := finalMapping(args.Config.KindMap, r.Kind()); mapped {
			if macro, mapped = f.mappedMacro(to); mapped {
				return macro, f.declaredNames(macro, r.Name())
			}
		}
		return ownerSymbol{kind: r.Kind()}, nil
	}
	generated := func(r *rule.Rule) {
		macro, declared := declares(r)
		holders.add(fmt.Sprintf("generated %s %q", macro.kind, r.Name()), "rename one of the files", r.Name(), declared)
	}
	for _, r := range args.OtherGen {
		if !stays(r) {
			generated(r)
		}
	}
	buildFile := BuildFilePath(args.Config, args.Rel)
	if args.File != nil {
		buildFile = fileBuildPath(args.File)
	}
	notice := func(file, message string) {
		macroNamesTaken.add(NameTakenNotice{Path: file, Language: languageName, Message: message})
	}
	yielded := make(map[*rule.Rule]bool)
	yield := func(r *rule.Rule, holder string) {
		yielded[r] = true
		buildGraphOf(args.Config).withheld[label.New("", args.Rel, r.Name())] = true
		var sources []string
		for _, src := range ruleSources(args.File, r) {
			if name, local := LocalSource(args.Rel, src); local {
				sources = append(sources, path.Join(args.Rel, name))
			}
		}
		if len(sources) == 0 {
			sources = []string{buildFile}
		}
		for _, src := range sources {
			lost := Claimant{Name: r.Name(), Source: src, Kind: r.Kind()}
			notice(src, lost.lost()+": "+holder)
		}
	}
	created := slices.DeleteFunc(slices.Clone(result.Gen), stays)
	for _, first := range []bool{true, false} {
		for _, r := range created {
			macro, declared := declares(r)
			if first != (len(declared) > 0) {
				continue
			}
			if holder := holders.blocks(macro, r.Name(), declared); holder != "" {
				yield(r, holder)
			} else {
				generated(r)
			}
		}
	}
	if len(yielded) == 0 {
		return result
	}
	needs := func(r, old *rule.Rule) string {
		for _, lost := range created {
			if yielded[lost] && uses(r, lost.Name()) && (old == nil || !uses(old, lost.Name())) {
				return fmt.Sprintf("it needs %s %q, which dx does not generate", lost.Kind(), lost.Name())
			}
		}
		return ""
	}
	for again := true; again; {
		again = false
		for _, r := range created {
			if need := needs(r, nil); need != "" && !yielded[r] {
				yield(r, need)
				again = true
			}
		}
	}
	for _, r := range result.Gen {
		if old, found := existing(r); found {
			if need := needs(r, old); need != "" {
				yielded[r] = true
				notice(buildFile, fmt.Sprintf("%s keeps %s %q as it is: %s", buildFile, r.Kind(), r.Name(), need))
			}
		}
	}
	gen, imports := result.Gen, result.Imports
	result.Gen, result.Imports = nil, nil
	for i, r := range gen {
		if !yielded[r] {
			result.Gen, result.Imports = append(result.Gen, r), append(result.Imports, imports[i])
		}
	}
	return result
}

func uses(r *rule.Rule, name string) bool {
	return slices.ContainsFunc(r.AttrKeys(), func(attr string) bool {
		return attr != "name" && slices.Contains(stringsIn(r.Attr(attr)), ":"+name)
	})
}
