package common

import (
	"cmp"
	_ "embed"
	"encoding/json"
	"fmt"
	"maps"
	"path"
	"slices"
	"strconv"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

//go:embed upstream.json
var upstreamJSON []byte

type upstreamFile struct {
	module, pkg, name string
}

var upstreamRules = sync.OnceValue(func() map[upstreamFile]map[string]bool {
	var table map[string]map[string]map[string]string
	if err := json.Unmarshal(upstreamJSON, &table); err != nil {
		panic(fmt.Errorf("upstream.json: %w", err))
	}
	rules := make(map[upstreamFile]map[string]bool, len(table))
	for file, targets := range table {
		from, err := label.Parse(file)
		if err != nil {
			panic(fmt.Errorf("upstream.json: %w", err))
		}
		symbols := make(map[string]bool)
		for _, names := range targets {
			for symbol := range names {
				symbols[symbol] = true
			}
		}
		rules[upstreamFile{from.Repo, from.Pkg, from.Name}] = symbols
	}
	return rules
})

var ownerAttrs = []string{"srcs", "hdrs", "moc_hdrs", "main", "crate_root", "src", "sig", "csrcs"}

var uncheckedTags = []string{"no-format", "no-lint", "no-typecheck"}

const filegroupKind = "filegroup"

var checkedAttrs = []string{"html", "refs", "values"}

const (
	embedAttr         = "embed"
	crateAttr         = "crate"
	autoloadFilesAttr = "autoload_files"
	stringImportsAttr = "string_srcs"

	deployPackage = "deploy"
)

type ownerClass int

const (
	notOwner ownerClass = iota
	ourRule
	thirdPartyRule
	externalRule
	uncheckedGroup
	checkedElsewhere
	unreadableCall
	localMacro
)

const (
	reasonForeignSchema    = "foreign_schema"
	reasonThirdParty       = "third_party"
	reasonUnreadable       = "unreadable"
	reasonUnreadableTarget = "unreadable_target"
)

type Owner struct {
	Kind string
	Name string
	Attr string

	class  ownerClass
	macro  bool
	rule   string
	target string
}

func (o Owner) Ours() bool { return o.class == ourRule && !o.macro }

func (o Owner) LeavesOut() bool { return o.class == uncheckedGroup || o.class == checkedElsewhere }

func (o Owner) Covers(kind, name string) bool {
	return !o.Ours() && (o.Name == name || o.target == name || o.rule == kind && o.class != externalRule)
}

func (o Owner) label() string {
	if o.Name == "" {
		return "a " + o.Kind
	}
	return fmt.Sprintf("%s %q", o.Kind, o.Name)
}

type defaultSourcesOf struct{ globs, instead []string }

var defaultSources = map[string]defaultSourcesOf{}

func RegisterDefaultSources(kind string, globs []string, instead ...string) {
	defaultSources[kind] = defaultSourcesOf{globs: globs, instead: append(instead, "srcs")}
}

func defaultFiles(file *rule.File, kind string, set func(attr string) bool) []string {
	known, registered := defaultSources[kind]
	if !registered || slices.ContainsFunc(known.instead, set) {
		return nil
	}
	return walkGlob(file, globCall{include: known.globs})
}

type Owners struct {
	files  map[string][]Owner
	taken  map[string]bool
	embeds map[string][]Owner
	crates map[string][]Owner
	unread []Owner
	beyond []Owner
	others map[label.Label]Owner
	filled []string
}

func FileOwners(args language.GenerateArgs, kinds map[string]rule.KindInfo) *Owners {
	if args.File == nil || args.File.File == nil || args.Config == nil {
		return &Owners{}
	}
	cache, there := "owners", withFolderKinds(args.Config, args.Rel)
	if there != args.Config {
		cache = "owners seen from other folders"
	}
	find := func(given ...string) *Owners {
		return Cached(args.Config, cache, strings.Join(append(given, args.Rel+ownerKindsKey(kinds)), "\x00"), func() *Owners {
			args := args
			args.Config = there
			f := newOwnerFinder(args, kinds)
			f.given = given
			in := starlarkScope{file: newStarlarkFile(args.Rel, args.File.File), vars: make(map[string]starlarkValue), top: true}
			f.run(args.File.File.Stmt, in)
			f.claimElsewhere(in)
			return f.owners
		})
	}
	owners := find()
	if given := owners.givenSources(args); len(given) > 0 {
		return find(given...)
	}
	return owners
}

func (o *Owners) givenSources(args language.GenerateArgs) (given []string) {
	if len(o.filled) == 0 {
		return nil
	}
	for _, r := range args.OtherGen {
		if slices.Contains(o.filled, r.Name()) && len(ruleSources(args.File, r)) > 0 {
			given = append(given, r.Name())
		}
	}
	return given
}

func ownerKindsKey(kinds map[string]rule.KindInfo) string {
	var differing []string
	all := registeredKinds()
	for kind, info := range kinds {
		registered, known := all[kind]
		if fills := fillsAttrs(info); !known || fills != fillsAttrs(registered) {
			differing = append(differing, "\x00"+kind+"\x00"+strconv.FormatBool(fills))
		}
	}
	slices.Sort(differing)
	return strings.Join(differing, "")
}

func (f *ownerFinder) claimElsewhere(in starlarkScope) {
	for _, stmt := range f.args.File.File.Stmt {
		call, ok := stmt.(*build.CallExpr)
		if !ok || !in.file.builtin(call, "exports_files") {
			continue
		}
		written := f.dict(call, in).keys
		exported := written["srcs"]
		if len(call.List) > 0 {
			if key, value := keyword(call.List[0]); key == "" {
				exported = f.eval(value, in)
			}
		}
		for _, visible := range written["visibility"].items {
			reader, err := label.Parse(visible)
			if err != nil || reader.Name != "__pkg__" || f.external(reader) || reader.Pkg == f.args.Rel {
				continue
			}
			others := f.sourcesFrom(reader.Pkg)
			for _, item := range exported.items {
				name, local := LocalSource(f.args.Rel, item)
				owner, listed := others[label.New("", f.args.Rel, name)]
				if local && listed && !slices.ContainsFunc(f.owners.files[name], Owner.Ours) {
					f.owners.files[name] = append(f.owners.files[name], owner)
				}
			}
		}
	}
}

func (f *ownerFinder) sourcesFrom(pkg string) map[label.Label]Owner {
	c := f.args.Config
	return Cached(c, "sources of other packages", pkg+ownerKindsKey(f.kinds), func() map[label.Label]Owner {
		file := loadBuildFile(c, pkg)
		if file == nil {
			return nil
		}
		there := folderMacrosAt(c, pkg)
		other := newOwnerFinder(language.GenerateArgs{Config: there.apply(c), Dir: absPath(c, pkg), File: file, Rel: pkg}, f.kinds)
		for _, kindMap := range slices.Backward(there.kindMaps) {
			above := c.Clone()
			above.KindMap = kindMap
			for _, kinds := range []map[string]rule.KindInfo{f.kinds, registeredKinds()} {
				for written, kind := range writtenKinds(above, kinds) {
					if _, known := other.original[written]; !known {
						other.original[written] = kind
					}
				}
			}
		}
		other.run(file.File.Stmt, starlarkScope{file: newStarlarkFile(pkg, file.File), vars: make(map[string]starlarkValue), top: true})
		return other.owners.others
	})
}

func (o *Owners) Of(file string) []Owner { return o.files[file] }

func (o *Owners) TakenByDefault(file string) bool { return o.taken[file] }

func (o *Owners) OfCrate(target string) []Owner { return o.crates[target] }

func (o *Owners) Where(match func(Owner) bool) map[string]bool {
	files := make(map[string]bool)
	for file, owners := range o.files {
		if slices.ContainsFunc(owners, match) {
			files[file] = true
		}
	}
	return files
}

func (o *Owners) OnlyUpstreamBeside(file, kind, name string) bool {
	owners := slices.DeleteFunc(slices.Clone(o.files[file]), func(owner Owner) bool {
		return owner.Ours() && owner.Kind == kind && owner.Name == name
	})
	return len(owners) > 0 && !slices.ContainsFunc(owners, func(owner Owner) bool {
		return owner.class != thirdPartyRule && owner.class != externalRule
	})
}

func (o *Owners) Names(file, kind string) (names []string, unnamed bool) {
	for _, owner := range o.files[file] {
		switch {
		case !owner.Ours() || owner.Kind != kind:
		case owner.Name == "":
			unnamed = true
		case !slices.Contains(names, owner.Name):
			names = append(names, owner.Name)
		}
	}
	return names, unnamed
}

func (o *Owners) Left(files []string, kind, conventional string) []string {
	unread := o.Unread(kind, conventional)
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		names, unnamed := o.Names(file, kind)
		return !slices.Contains(names, conventional) && (unread || unnamed || len(names) > 0 || len(o.Embedding(file, kind)) > 0)
	})
}

func (o *Owners) Embedding(file, kind string) []Owner {
	var embedding []Owner
	for _, owner := range o.files[file] {
		embedding = append(embedding, o.embedding(owner.target, kind)...)
	}
	return embedding
}

func (o *Owners) Embedded(target, kind string) bool { return len(o.embedding(target, kind)) > 0 }

func (o *Owners) embedding(target, kind string) []Owner {
	var found []Owner
	seen := make(map[string]bool)
	for queue := []string{target}; len(queue) > 0; queue = queue[1:] {
		if queue[0] == "" || seen[queue[0]] {
			continue
		}
		seen[queue[0]] = true
		for _, owner := range o.embeds[queue[0]] {
			queue = append(queue, owner.target)
			if owner.Ours() && owner.Kind == kind {
				found = append(found, owner)
			}
		}
	}
	return found
}

func (o *Owners) NotHeld(files []string, kind string, names ...string) []string {
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		holders, _ := o.Names(file, kind)
		return len(holders) > 0 && !slices.ContainsFunc(holders, func(holder string) bool { return slices.Contains(names, holder) })
	})
}

func (o *Owners) Unread(kind, conventional string) bool {
	return slices.ContainsFunc(o.unread, func(owner Owner) bool {
		return owner.Kind == kind && (owner.Name != conventional || owner.Attr == embedAttr) || o.Embedded(owner.target, kind)
	})
}

func (o *Owners) Hidden(file, kind, conventional string) bool {
	names, unnamed := o.Names(file, kind)
	return len(names) == 0 && (unnamed || o.Unread(kind, conventional))
}

func (o *Owners) WithoutHidden(files []string, kind string, targetName func(file string) (string, error)) []string {
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		conventional, err := targetName(file)
		return err == nil && o.Hidden(file, kind, conventional)
	})
}

func (o *Owners) adopts(file string, planned *rule.Rule) bool {
	kind, conventional := planned.Kind(), planned.Name()
	written := o.sourcesOf(kind, conventional)
	if written[file] {
		return len(written) > 1
	}
	names, _ := o.Names(file, kind)
	return len(names) > 0 || o.Hidden(file, kind, conventional)
}

func (o *Owners) sourcesOf(kind, name string) map[string]bool {
	return o.Where(func(owner Owner) bool { return owner.Ours() && owner.Kind == kind && owner.Name == name })
}

func (o *Owners) filledByMacro(name string) bool {
	return len(o.Where(func(owner Owner) bool { return owner.macro && owner.Name == name })) > 0
}

func (o *Owners) testsOther(args language.GenerateArgs, file string, planned *rule.Rule) *rule.Rule {
	written := o.sourcesOf(planned.Kind(), planned.Name())
	existing := ExistingRule(args.File, planned.Kind(), planned.Name())
	if existing == nil || len(written) == 0 || written[file] || lostSources(args, existing) {
		return nil
	}
	return hold(existing)
}

func (o *Owners) AppTargets(file *rule.File, kind, app, conventional string, srcs []string, appName func(*rule.Rule) string) []string {
	var named, holders []string
	if file != nil {
		for _, r := range file.Rules {
			if r.Kind() != kind {
				continue
			}
			if appName(r) == app {
				named = append(named, r.Name())
			}
			unread := slices.ContainsFunc(o.unread, func(owner Owner) bool { return owner.Kind == kind && owner.Name == r.Name() })
			if unread || !slices.ContainsFunc(srcs, func(src string) bool {
				names, _ := o.Names(src, kind)
				return !slices.Contains(names, r.Name())
			}) {
				holders = append(holders, r.Name())
			}
		}
	}
	switch {
	case len(named) > 0:
		return named
	case len(srcs) > 0 && len(holders) > 0:
		return holders
	}
	return []string{conventional}
}

func (o *Owners) WithoutKept(file *rule.File) *Owners {
	left := &Owners{files: make(map[string][]Owner, len(o.files)), embeds: o.embeds, crates: o.crates, unread: o.unread}
	for name, owners := range o.files {
		left.files[name] = slices.DeleteFunc(slices.Clone(owners), func(owner Owner) bool {
			r := ExistingRule(file, owner.Kind, owner.Name)
			return r != nil && r.ShouldKeep()
		})
	}
	return left
}

func (o *Owners) Choose(files []string, kind, conventional string) (string, error) {
	return o.choose(files, kind, conventional, func(owner Owner) (string, bool) {
		return owner.Name, owner.Name != "" && owner.Ours() && owner.Kind == kind
	})
}

func (o *Owners) Dependency(file, conventional string, kinds ...string) (string, error) {
	for _, match := range []func(Owner) bool{
		func(owner Owner) bool { return owner.class != externalRule && slices.Contains(kinds, owner.rule) },
		func(owner Owner) bool { return owner.class == unreadableCall },
	} {
		name, err := o.choose([]string{file}, kinds[0], conventional, func(owner Owner) (string, bool) {
			return owner.target, owner.target != "" && match(owner)
		})
		if name != "" || err != nil {
			return name, err
		}
	}
	var labels []string
	for _, owner := range o.files[file] {
		labels = append(labels, owner.label())
	}
	slices.Sort(labels)
	return "", fmt.Errorf("%s is in %s, and no other target can depend on that; add a %s that lists it", file, strings.Join(slices.Compact(labels), ", "), kinds[0])
}

func (o *Owners) choose(files []string, kind, conventional string, match func(Owner) (string, bool)) (string, error) {
	var names, tied []string
	for _, file := range files {
		for _, owner := range o.files[file] {
			name, ok := match(owner)
			if !ok {
				continue
			}
			names = append(names, name)
			if !slices.Contains(tied, file) {
				tied = append(tied, file)
			}
		}
	}
	slices.Sort(names)
	names = slices.Compact(names)
	switch {
	case len(names) == 0:
		return "", nil
	case slices.Contains(names, conventional):
		return conventional, nil
	case len(names) == 1:
		return names[0], nil
	}
	verb, them := "is", "it"
	if len(tied) > 1 {
		verb, them = "are", "them"
	}
	return "", fmt.Errorf("%s %s in %s targets %s, and none is named %s; keep %s in one, or give one that name", strings.Join(tied, ", "), verb, kind, strings.Join(names, ", "), conventional, them)
}

func (o *Owners) placeable(file string) bool {
	owners := o.files[file]
	return slices.ContainsFunc(owners, Owner.Ours) ||
		!slices.ContainsFunc(owners, func(owner Owner) bool { return owner.class != externalRule })
}

type ownerFinder struct {
	*starlarkRunner
	original map[string]string
	owners   *Owners
	target   Owner
	written  *build.CallExpr
	scope    starlarkScope
	mapped   bool
	given    []string
}

func newOwnerFinder(args language.GenerateArgs, kinds map[string]rule.KindInfo) *ownerFinder {
	f := &ownerFinder{original: writtenKinds(args.Config, registeredKinds()), owners: &Owners{files: make(map[string][]Owner), taken: make(map[string]bool), embeds: make(map[string][]Owner), crates: make(map[string][]Owner), others: make(map[label.Label]Owner)}}
	maps.Copy(f.original, writtenKinds(args.Config, kinds))
	f.starlarkRunner = &starlarkRunner{starlarkReader{args, kinds}, f.visitCall}
	return f
}

func originalKind(c *config.Config, kinds map[string]rule.KindInfo) func(wrapped string) (string, bool) {
	if len(c.KindMap) == 0 {
		return func(wrapped string) (string, bool) {
			_, ok := kinds[wrapped]
			return wrapped, ok
		}
	}
	return func(wrapped string) (string, bool) {
		original, found := "", false
		take := func(kind string) {
			if _, ok := kinds[kind]; ok && (!found || kind < original) && mappedKind(c.KindMap, kind) == wrapped {
				original, found = kind, true
			}
		}
		take(wrapped)
		for kind := range c.KindMap {
			take(kind)
		}
		return original, found
	}
}

func writtenKinds(c *config.Config, kinds map[string]rule.KindInfo) map[string]string {
	original := make(map[string]string, len(kinds))
	if len(c.KindMap) == 0 {
		for kind := range kinds {
			original[kind] = kind
		}
		return original
	}
	for kind := range kinds {
		mapped := mappedKind(c.KindMap, kind)
		if first, taken := original[mapped]; !taken || kind < first {
			original[mapped] = kind
		}
	}
	return original
}

func upstreamRule(c *config.Config, from label.Label, symbol string) bool {
	if from.Repo == "" {
		return false
	}
	for file, symbols := range upstreamRules() {
		if file.pkg != from.Pkg || file.name != from.Name || !symbols[symbol] {
			continue
		}
		if from.Repo == file.module || c.ModuleToApparentName != nil && c.ModuleToApparentName(file.module) == from.Repo {
			return true
		}
	}
	return false
}

func mappedTo(c *config.Config, name string, from label.Label, rel string) bool {
	for _, mapped := range c.KindMap {
		if mapped.KindName != name {
			continue
		}
		if load, err := label.Parse(mapped.KindLoad); err == nil && load.Abs("", rel) == from {
			return true
		}
	}
	return false
}

func foreignKind(c *config.Config, file *rule.File, kind string) (string, bool) {
	if _, aliased := c.AliasMap[kind]; aliased || file.File == nil {
		return "", false
	}
	for _, stmt := range file.File.Stmt {
		load, ok := stmt.(*build.LoadStmt)
		if !ok {
			continue
		}
		i := slices.IndexFunc(load.To, func(to *build.Ident) bool { return to.Name == kind })
		if i < 0 {
			continue
		}
		from, err := label.Parse(load.Module.Value)
		if err != nil {
			return "", false
		}
		from = from.Abs("", file.Pkg)
		return load.Module.Value + "%" + load.From[i].Name, upstreamRule(c, from, load.From[i].Name) && !mappedTo(c, kind, from, file.Pkg)
	}
	return "", false
}

type ownerSymbol struct {
	class ownerClass
	kind  string
	file  *starlarkFile
	def   *build.DefStmt
	made  *build.CallExpr
}

func (f *ownerFinder) resolve(name string, in *starlarkFile, top bool) ownerSymbol {
	c := f.args.Config
	if top {
		written := name
		if wrapped, aliased := c.AliasMap[name]; aliased {
			written = wrapped
		}
		symbol, loaded := in.loads[name]
		kind, known := f.original[written]
		if known && (written != name || !loaded || mappedTo(c, name, symbol.from, f.args.Rel) || !upstreamRule(c, symbol.from, symbol.name)) {
			return f.dxRule(kind)
		}
	}
	return f.definition(name, in, top)
}

func (f *ownerFinder) definition(name string, in *starlarkFile, top bool) ownerSymbol {
	c := f.args.Config
	for depth, followed := 0, false; depth < maxMacroDepth; depth++ {
		if symbol, loaded := in.loads[name]; loaded {
			external := f.external(symbol.from)
			switch {
			case f.fromRulesDx(symbol.from) && (symbol.from.Pkg == deployPackage || bundleRules[symbol.name]):
				return ownerSymbol{}
			case f.fromRulesDx(symbol.from):
				return ownerSymbol{class: ourRule, kind: symbol.name}
			case upstreamRule(c, symbol.from, symbol.name):
				return ownerSymbol{class: thirdPartyRule, kind: symbol.name}
			case !top && f.languageKind(symbol.name):
				return ownerSymbol{class: ourRule, kind: symbol.name}
			case external:
				return ownerSymbol{class: externalRule, kind: symbol.name}
			}
			if in = f.load(symbol.from); in == nil {
				return ownerSymbol{class: unreadableCall}
			}
			name, followed = symbol.name, true
			continue
		}
		if def := in.defs[name]; def != nil {
			return ownerSymbol{class: localMacro, kind: name, file: in, def: def}
		}
		value, assigned := in.assigns[name]
		if !assigned {
			switch {
			case followed:
				return ownerSymbol{class: unreadableCall}
			case f.languageKind(name):
				return ownerSymbol{class: ourRule, kind: name}
			}
			return ownerSymbol{}
		}
		if other, renamed := value.(*build.Ident); renamed && other.Name != name {
			name, followed = other.Name, false
			continue
		}
		made := As[*build.CallExpr](value)
		if in.builtin(made, "rule") {
			return ownerSymbol{}
		}
		if in.builtin(made, "macro") {
			return f.symbolicMacro(name, made, in)
		}
		break
	}
	return ownerSymbol{class: unreadableCall}
}

func (f *ownerFinder) dxRule(kind string) ownerSymbol {
	info, own := f.kinds[kind]
	if !own {
		info = registeredKinds()[kind]
	}
	if !fillsAttrs(info) {
		return ownerSymbol{}
	}
	return ownerSymbol{class: ourRule, kind: kind}
}

func fillsAttrs(info rule.KindInfo) bool {
	return len(info.NonEmptyAttrs) > 0 || len(info.MergeableAttrs) > 0
}

func (f *ownerFinder) symbolicMacro(name string, made *build.CallExpr, in *starlarkFile) ownerSymbol {
	for _, arg := range made.List {
		if key, value := keyword(arg); key == "implementation" {
			if impl, ok := value.(*build.Ident); ok && in.defs[impl.Name] != nil {
				return ownerSymbol{class: localMacro, kind: name, file: in, def: in.defs[impl.Name], made: made}
			}
		}
	}
	return ownerSymbol{class: unreadableCall}
}

func (f *ownerFinder) fromRulesDx(from label.Label) bool {
	c := f.args.Config
	if !f.external(from) {
		return c.RepoName == rulesDxModule && from.Name == "defs.bzl" && !strings.Contains(from.Pkg, "/")
	}
	return from.Repo == rulesDxModule || c.ModuleToApparentName != nil && c.ModuleToApparentName(rulesDxModule) == from.Repo
}

func (f *ownerFinder) visitCall(call *build.CallExpr, in starlarkScope) {
	symbol, name := f.called(call, in)
	if symbol.class == notOwner {
		return
	}
	if in.top {
		f.written, f.scope, f.target = call, in, Owner{Kind: name}
		f.target.target, _ = f.dict(call, in).keys["name"].single()
		if slices.Contains(f.args.File.File.Stmt, build.Expr(call)) {
			f.target.Name = f.target.target
		}
		if symbol.class == ourRule && !f.renamed(name, symbol.kind) {
			f.target.Kind = symbol.kind
		}
	}
	if symbol.class == localMacro && in.depth < maxMacroDepth {
		f.follow(call, symbol, in)
		return
	}
	if symbol.class == localMacro || symbol.class == unreadableCall {
		f.nameUnread(call, in)
		return
	}
	f.own(call, symbol, in)
	wrapper, found := f.mappedWrapper(call, in)
	switch {
	case !found || f.losesSources(symbol.kind):
	case slices.Contains(f.given, f.target.target) || f.passesSources(call, symbol.kind, in):
		f.ownPlain(wrapper)
	default:
		f.owners.filled = append(f.owners.filled, f.target.target)
		f.mapped = true
		f.follow(call, wrapper, in)
		f.mapped = false
	}
}

func (f *ownerFinder) losesSources(kind string) bool {
	loses := func(name string, sources func(r *rule.Rule) bool) bool {
		return slices.ContainsFunc(f.args.File.Rules, func(r *rule.Rule) bool { return r.Name() == name && sources(r) })
	}
	lost := func(r *rule.Rule) bool { return lostSources(f.args, r) }
	return loses(f.target.target, func(r *rule.Rule) bool {
		if len(ruleSources(f.args.File, r)) > 0 {
			return lost(r)
		}
		for attr := range registeredKinds()[kind].NonEmptyAttrs {
			for _, value := range attrLabels(f.args.File, r, attr) {
				if name, sibling := SiblingName(f.args.Config, f.args.Rel, value); sibling && loses(name, lost) {
					return true
				}
			}
		}
		return false
	})
}

func (f *ownerFinder) passesSources(call *build.CallExpr, kind string, in starlarkScope) bool {
	attrs, info := f.dict(call, in), registeredKinds()[kind]
	for attr, value := range attrs.keys {
		source := holdsFiles(attr) || attr == autoloadFilesAttr || info.NonEmptyAttrs[attr] && !info.ResolveAttrs[attr]
		if source && (value.unread || len(value.items) > 0) {
			return true
		}
	}
	return attrs.unread
}

func (f *ownerFinder) ownPlain(wrapper ownerSymbol) {
	in := starlarkScope{file: wrapper.file, vars: make(map[string]starlarkValue), depth: 1}
	params := parameters(wrapper.def)
	locals := localNames(wrapper.def)
	if f.target.target == "" || !slices.Contains(params, "name") || slices.Contains(locals, "name") {
		return
	}
	for _, name := range append(params, locals...) {
		in.vars[name] = unreadValue
	}
	in.vars["name"] = starlarkString(f.target.target)
	for _, stmt := range wrapper.def.Body {
		if returns(stmt) {
			return
		}
		call, direct := stmt.(*build.CallExpr)
		if !direct {
			continue
		}
		symbol, _ := f.called(call, in)
		if slices.Contains([]ownerClass{notOwner, localMacro, unreadableCall}, symbol.class) {
			continue
		}
		if plain, found := f.plainTarget(call, in); found {
			f.own(plain, symbol, in)
		}
	}
}

func (f *ownerFinder) plainTarget(call *build.CallExpr, in starlarkScope) (*build.CallExpr, bool) {
	plain := &build.CallExpr{X: call.X}
	named, sourced := false, false
	for _, arg := range call.List {
		attr, value := keyword(arg)
		texts := []build.Expr{value}
		list, listed := value.(*build.ListExpr)
		if listed {
			texts = list.List
		}
		readable := attr != "" && !slices.ContainsFunc(texts, func(text build.Expr) bool {
			_, literal := f.eval(text, in).single()
			return !literal || !joinsName(text)
		})
		switch {
		case attr == "name":
			name, _ := f.eval(value, in).single()
			named = readable && !listed && name != f.target.target
		case holdsFiles(attr):
			if !readable {
				return nil, false
			}
			sourced = true
		}
		if readable {
			plain.List = append(plain.List, arg)
		}
	}
	return plain, named && sourced
}

func joinsName(expr build.Expr) bool {
	joins := true
	build.Walk(expr, func(e build.Expr, _ []build.Expr) {
		switch e := e.(type) {
		case *build.StringExpr, *build.ParenExpr, *build.TupleExpr:
		case *build.Ident:
			joins = joins && e.Name == "name"
		case *build.BinaryExpr:
			joins = joins && (e.Op == "+" || e.Op == "%")
		case *build.DotExpr:
			joins = joins && e.Name == "format"
		case *build.CallExpr:
			_, method := e.X.(*build.DotExpr)
			joins = joins && method
		default:
			joins = false
		}
	})
	return joins
}

func returns(stmt build.Expr) (found bool) {
	build.Walk(stmt, func(e build.Expr, _ []build.Expr) {
		_, result := e.(*build.ReturnStmt)
		found = found || result
	})
	return found
}

func localNames(def *build.DefStmt) (names []string) {
	for _, stmt := range def.Body {
		build.WalkStatements(stmt, func(e build.Expr, _ []build.Expr) error {
			switch s := e.(type) {
			case *build.AssignExpr:
				names = append(names, idents(s.LHS)...)
			case *build.ForStmt:
				names = append(names, idents(s.Vars)...)
			case *build.DefStmt:
				names = append(names, s.Name)
			}
			return nil
		})
	}
	return names
}

func (f *ownerFinder) mappedWrapper(call *build.CallExpr, in starlarkScope) (ownerSymbol, bool) {
	c := f.args.Config
	fn, named := call.X.(*build.Ident)
	if !named || !in.top || in.depth > 0 || !c.MapsKinds {
		return ownerSymbol{}, false
	}
	name, file := fn.Name, in.file
	_, kept := keptMacros(c)[name]
	_, aliased := c.AliasMap[name]
	mapped := slices.ContainsFunc(As[[]mappedMacro](c.Exts[mappedMacrosKey]), func(macro mappedMacro) bool { return macro.kind == name || macro.name == name })
	if !mapped || aliased && !kept {
		return ownerSymbol{}, false
	}
	if to, found := finalMapping(c.KindMap, name); found && convertedKind(c, name) && !rule.ShouldKeep(call) && slices.Contains(f.args.File.File.Stmt, build.Expr(call)) {
		from := macroFile(c, f.args.Rel, to.KindLoad)
		if f.external(from) || from.Relative {
			return ownerSymbol{}, false
		}
		name, file = to.KindName, f.load(from)
	}
	if file == nil {
		return ownerSymbol{}, false
	}
	symbol := f.definition(name, file, true)
	return symbol, symbol.class == localMacro
}

func (f *ownerFinder) renamed(name, kind string) bool {
	if wrapped, aliased := f.args.Config.AliasMap[name]; aliased {
		name = wrapped
	}
	return f.original[name] != kind
}

func (f *ownerFinder) called(call *build.CallExpr, in starlarkScope) (ownerSymbol, string) {
	switch fn := call.X.(type) {
	case *build.Ident:
		if _, bound := in.vars[fn.Name]; bound && !in.top {
			return ownerSymbol{class: unreadableCall}, fn.Name
		}
		if slices.Contains(pureFunctions, fn.Name) && in.file.builtin(call, fn.Name) {
			return ownerSymbol{}, fn.Name
		}
		if in.file.builtin(call, filegroupKind) && f.tagsUnchecked(call, in) {
			return ownerSymbol{class: uncheckedGroup, kind: filegroupKind}, fn.Name
		}
		symbol := f.resolve(fn.Name, in.file, in.top)
		if f.unreadGroup(symbol, fn.Name, in) && f.tagsUnchecked(call, in) {
			return ownerSymbol{class: uncheckedGroup, kind: filegroupKind}, fn.Name
		}
		if kind, found := f.mappedAway(call, fn.Name, in.file); found {
			return f.dxRule(kind), kind
		}
		return symbol, fn.Name
	case *build.DotExpr:
		if owner, ok := fn.X.(*build.Ident); ok && owner.Name == "native" {
			if f.languageKind(fn.Name) {
				return ownerSymbol{class: ourRule, kind: fn.Name}, fn.Name
			}
			if fn.Name == filegroupKind && f.tagsUnchecked(call, in) {
				return ownerSymbol{class: uncheckedGroup, kind: filegroupKind}, fn.Name
			}
			return ownerSymbol{}, fn.Name
		}
		if slices.Contains(pureMethods, fn.Name) {
			return ownerSymbol{}, fn.Name
		}
		return ownerSymbol{class: unreadableCall}, build.FormatString(fn)
	}
	return ownerSymbol{class: unreadableCall}, build.FormatString(call.X)
}

func (f *ownerFinder) mappedAway(call *build.CallExpr, name string, in *starlarkFile) (string, bool) {
	c := f.args.Config
	kind, macro := keptMacros(c)[name]
	if !macro {
		kind = name
	}
	if !f.languageKind(kind) || !macro && !convertedKind(c, kind) || !slices.Contains(f.args.File.File.Stmt, build.Expr(call)) {
		return "", false
	}
	if !macro && !rule.ShouldKeep(call) {
		return kind, true
	}
	_, known := f.original[kind]
	symbol, loaded := in.loads[name]
	return kind, !known && (!loaded || !upstreamRule(c, symbol.from, symbol.name))
}

func (f *ownerFinder) unreadGroup(symbol ownerSymbol, name string, in starlarkScope) bool {
	unread := symbol.class == unreadableCall || symbol.class == externalRule
	group, mapped := finalMapping(f.args.Config.KindMap, filegroupKind)
	return unread && in.top && mapped && group.KindName == name
}

func (f *ownerFinder) tagsUnchecked(call *build.CallExpr, in starlarkScope) bool {
	tags := f.dict(call, in).keys["tags"].items
	return !slices.ContainsFunc(uncheckedTags, func(tag string) bool { return !slices.Contains(tags, tag) })
}

func (f *ownerFinder) follow(call *build.CallExpr, symbol ownerSymbol, in starlarkScope) {
	callee := starlarkScope{file: symbol.file, vars: make(map[string]starlarkValue), depth: in.depth + 1}
	defaults := starlarkScope{file: symbol.file, vars: maps.Clone(f.globals(symbol.file, in.depth+1)), top: true, depth: in.depth + 1}
	passed := starlarkValue{keys: make(map[string]starlarkValue)}
	if symbol.made != nil {
		passed = f.attrDefaults(symbol.made, defaults)
	}
	positional, starred := 0, false
	for _, arg := range call.List {
		key, value := keyword(arg)
		if star, ok := arg.(*build.UnaryExpr); ok {
			if star.Op == "**" {
				passed = passed.overlaid(f.eval(star.X, in))
			} else {
				starred = true
			}
			continue
		}
		if key == "" {
			if positional < len(symbol.def.Params) {
				key, _ = parameter(symbol.def.Params[positional])
			}
			positional++
		}
		passed = passed.with(key, f.eval(value, in))
	}
	for _, param := range symbol.def.Params {
		name, value := parameter(param)
		if star, ok := param.(*build.UnaryExpr); ok {
			callee.vars[name] = unreadValue
			if star.Op == "**" {
				callee.vars[name] = passed
			}
			continue
		}
		written, found := passed.keys[name]
		switch {
		case found:
			passed = passed.without(name)
		case value != nil && !starred:
			written = f.eval(value, defaults)
			if passed.open {
				written = written.unreadable()
			}
		default:
			written = unreadValue
		}
		callee.vars[name] = written
	}
	f.run(symbol.def.Body, callee)
}

func (f *ownerFinder) attrDefaults(made *build.CallExpr, in starlarkScope) starlarkValue {
	out := starlarkValue{keys: make(map[string]starlarkValue)}
	for _, arg := range made.List {
		key, value := keyword(arg)
		attrs, literal := value.(*build.DictExpr)
		if key != "attrs" || !literal {
			continue
		}
		for _, kv := range attrs.List {
			name, named := f.eval(kv.Key, in).single()
			attr, made := kv.Value.(*build.CallExpr)
			if !named || !made {
				continue
			}
			out.keys[name] = starlarkValue{null: true}
			for _, option := range attr.List {
				if option, written := keyword(option); option == "default" {
					out.keys[name] = f.attrDefault(attr, f.eval(written, in), in)
				}
			}
		}
	}
	return out
}

func (f *ownerFinder) attrDefault(attr *build.CallExpr, value starlarkValue, in starlarkScope) starlarkValue {
	kind, method := attr.X.(*build.DotExpr)
	if !f.mapped || !method || !slices.Contains([]string{"label", "label_list"}, kind.Name) {
		return value
	}
	value.items = slices.Clone(value.items)
	for i, item := range value.items {
		value.items[i] = CanonicalLabel(label.New(f.args.Config.RepoName, in.file.pkg, ""), item).String()
	}
	return value
}

func (f *ownerFinder) own(call *build.CallExpr, symbol ownerSymbol, in starlarkScope) {
	if in.depth == 0 && symbol.class == ourRule && slices.Contains(configKinds, symbol.kind) {
		return
	}
	owner := f.target
	owner.class, owner.macro, owner.rule = symbol.class, in.depth > 0, symbol.kind
	attrs := f.dict(call, in)
	if owner.macro {
		owner.Kind = symbol.kind
		if name, read := attrs.keys["name"].single(); read {
			owner.target = name
		}
	}
	if symbol.class == ourRule {
		owner.Attr = "srcs"
		files := defaultFiles(f.args.File, symbol.kind, func(attr string) bool { _, set := attrs.key(attr); return set })
		f.claim(starlarkValue{items: files}, owner)
		for _, name := range files {
			f.owners.taken[name] = true
		}
	}
	held := slices.Clone(ownerAttrs)
	for _, attr := range slices.Sorted(maps.Keys(attrs.keys)) {
		if symbol.class == ourRule && holdsFiles(attr) && !slices.Contains(held, attr) {
			held = append(held, attr)
		}
	}
	for _, attr := range held {
		value, found := attrs.key(attr)
		if !found {
			continue
		}
		owner.Attr = attr
		f.claim(value, owner)
		if value.unread && symbol.class == ourRule {
			owner.Attr = ""
			if owner.macro {
				f.nameUnread(f.written, f.scope)
			} else if !slices.Contains(f.owners.unread, owner) {
				f.owners.unread = append(f.owners.unread, owner)
			}
		}
	}
	f.claimEmbeds(attrs, owner)
	owner.Attr = crateAttr
	f.claimCrate(attrs.keys[crateAttr], owner)
}

func (f *ownerFinder) claimEmbeds(attrs starlarkValue, owner Owner) {
	value, found := attrs.key(embedAttr)
	if !found || owner.class != ourRule {
		return
	}
	owner.Attr = embedAttr
	for _, item := range value.items {
		if name, sibling := SiblingName(f.args.Config, f.args.Rel, item); sibling {
			f.owners.embeds[name] = append(f.owners.embeds[name], owner)
		}
	}
	if value.unread && !owner.macro {
		f.owners.unread = append(f.owners.unread, owner)
	}
}

func (f *ownerFinder) claim(value starlarkValue, owner Owner) {
	for _, item := range value.items {
		name, local := LocalSource(f.args.Rel, item)
		if name = path.Clean(name); !local || name == "." {
			f.owners.beyond = append(f.owners.beyond, owner)
			f.claimOther(item, owner)
			continue
		}
		if slices.Contains(f.owners.files[name], owner) {
			continue
		}
		f.owners.files[name] = append(f.owners.files[name], owner)
	}
}

func (f *ownerFinder) claimOther(item string, owner Owner) {
	source := CanonicalLabel(label.New(f.args.Config.RepoName, f.args.Rel, ""), item)
	if owner.class != ourRule || source.Repo != "" {
		return
	}
	target := label.New("", f.args.Rel, owner.target).String()
	f.owners.others[source] = Owner{Kind: owner.Kind, Name: target, class: checkedElsewhere}
}

func (f *ownerFinder) claimCrate(value starlarkValue, owner Owner) {
	for _, item := range value.items {
		name, sibling := SiblingName(f.args.Config, f.args.Rel, item)
		if sibling && !slices.Contains(f.owners.crates[name], owner) {
			f.owners.crates[name] = append(f.owners.crates[name], owner)
		}
	}
}

func (f *ownerFinder) nameUnread(call *build.CallExpr, in starlarkScope) {
	owner := f.target
	owner.class = unreadableCall
	args := f.dict(call, in)
	for key, value := range args.keys {
		if !slices.Contains([]string{"data", "deps", "name"}, key) {
			f.claim(value, owner)
		}
	}
	f.claimCrate(args.keys[crateAttr], owner)
	for _, arg := range call.List {
		if key, value := keyword(arg); key == "" {
			f.claim(f.eval(value, in), owner)
		}
	}
}

func HeldFiles(args language.GenerateArgs, listing func(kind, name string) bool) map[string]bool {
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	held := make(map[string]bool)
	for _, r := range MergedRules(args) {
		if !fillsAttrs(kinds[r.Kind()]) || slices.Contains(configKinds, r.Kind()) || listing(r.Kind(), r.Name()) {
			continue
		}
		for _, attr := range r.AttrKeys() {
			if !holdsFiles(attr) {
				continue
			}
			for _, name := range LocalSources(args.File, r, attr) {
				held[path.Clean(name)] = true
			}
		}
	}
	for _, r := range args.OtherGen {
		info := kinds[r.Kind()]
		if !fillsAttrs(info) || slices.Contains(configKinds, r.Kind()) || listing(r.Kind(), r.Name()) {
			continue
		}
		for _, attr := range r.AttrKeys() {
			if info.ResolveAttrs[attr] && holdsFiles(attr) {
				for _, name := range LocalSources(args.File, r, attr) {
					held[path.Clean(name)] = true
				}
			}
		}
	}
	readable := func(o Owner) bool {
		_, ours := kinds[o.Kind]
		return ours && args.File != nil && ExistingRule(args.File, o.Kind, o.Name) != nil
	}
	maps.Copy(held, FileOwners(args, kinds).Where(func(o Owner) bool { return o.LeavesOut() || o.Ours() && !readable(o) && !isWebBuild(o.Kind) }))
	return held
}

func holdsFiles(attr string) bool {
	return slices.Contains(ownerAttrs, attr) || slices.Contains(checkedAttrs, attr) || strings.HasSuffix(attr, "_srcs") && attr != stringImportsAttr
}

func CoveredBinary(args language.GenerateArgs, kinds map[string]rule.KindInfo, kind, want, src string) bool {
	return slices.ContainsFunc(FileOwners(args, kinds).Of(src), func(o Owner) bool {
		if !o.Ours() || o.Kind != kind || o.Name == want {
			return false
		}
		r := ExistingRule(args.File, kind, o.Name)
		return o.Name == "" || r != nil && (o.Attr == "main" || slices.Contains(BinaryMain(args.File, r), src))
	})
}

type UncheckedFile struct {
	Path   string `json:"path"`
	Reason string `json:"reason"`
	Rule   string `json:"rule"`
}

func (f UncheckedFile) Message() string {
	switch f.Reason {
	case reasonForeignSchema:
		return fmt.Sprintf("%s names the schema %s, but dx cannot list that schema in its package; dx does not check the file. Run dx generate on the package of the schema too. If Git, Bazel or dx ignores the schema, list the file in a target with that label in schemas", f.Path, f.Rule)
	case reasonThirdParty:
		return fmt.Sprintf("%s is in %s, a rule of another project; dx does not check it. To check it, list it in a target loaded from @rules_dx", f.Path, f.Rule)
	case reasonUnreadableTarget:
		return fmt.Sprintf("%s: dx cannot read which sources %s builds; write them as a list, constant, glob or select", f.Path, f.Rule)
	}
	return fmt.Sprintf("%s: dx cannot read which sources %s builds. Write them as a list, constant, glob or select; if it is a macro, call its rule directly", f.Path, f.Rule)
}

var (
	uncheckedFiles noticeQueue[UncheckedFile]
	skippedFiles   sync.Map
)

func TakeUncheckedFiles() []UncheckedFile {
	skippedFiles.Clear()
	return uncheckedFiles.take(func(a, b UncheckedFile) int {
		return cmp.Or(cmp.Compare(a.Path, b.Path), cmp.Compare(a.Reason, b.Reason), cmp.Compare(a.Rule, b.Rule))
	})
}

func NoticeForeignSchema(file, schema string) {
	uncheckedFiles.add(UncheckedFile{file, reasonForeignSchema, schema})
}

func (o Owner) unchecked(file string) (UncheckedFile, bool) {
	switch o.class {
	case thirdPartyRule, externalRule:
		return UncheckedFile{file, reasonThirdParty, o.label()}, true
	case unreadableCall:
		return UncheckedFile{file, reasonUnreadable, o.label()}, true
	case notOwner, ourRule, uncheckedGroup, checkedElsewhere, localMacro:
	}
	return UncheckedFile{}, false
}

func Placeable(args language.GenerateArgs, kinds map[string]rule.KindInfo, files []string) []string {
	owners := FileOwners(args, kinds)
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		found := owners.Of(file)
		if slices.ContainsFunc(found, Owner.LeavesOut) {
			return true
		}
		if slices.ContainsFunc(found, Owner.Ours) {
			return false
		}
		if slices.ContainsFunc(found, func(o Owner) bool { return o.class == ourRule }) {
			return true
		}
		placeable := owners.placeable(file)
		for _, owner := range found {
			if unchecked, ok := owner.unchecked(path.Join(args.Rel, file)); ok && (placeable || owner.class != externalRule) {
				queue, _ := skippedFiles.LoadOrStore(args.Rel, &noticeQueue[UncheckedFile]{})
				MustAs[*noticeQueue[UncheckedFile]](queue).add(unchecked)
			}
		}
		return !placeable
	})
}

func NoticeUncheckedFiles(args language.GenerateArgs) {
	if args.File == nil {
		return
	}
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	rules := MergedRules(args)
	placed := make(map[string]bool)
	for _, r := range rules {
		if _, ours := kinds[r.Kind()]; !ours {
			continue
		}
		for _, src := range ruleSources(args.File, r) {
			if name, local := LocalSource(args.Rel, src); local {
				placed[path.Join(args.Rel, name)] = true
			}
		}
	}
	if queue, ok := skippedFiles.LoadAndDelete(args.Rel); ok {
		for _, file := range MustAs[*noticeQueue[UncheckedFile]](queue).items {
			if !placed[file.Path] {
				uncheckedFiles.add(file)
			}
		}
	}
	for _, owner := range FileOwners(args, nil).unread {
		if owner.Name == "" || slices.ContainsFunc(rules, func(r *rule.Rule) bool { return r.Name() == owner.Name }) {
			uncheckedFiles.add(UncheckedFile{fileBuildPath(args.File), reasonUnreadableTarget, owner.label()})
		}
	}
}
