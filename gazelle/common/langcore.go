package common

import (
	"bytes"
	"cmp"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
	"golang.org/x/net/html/charset"
)

type Reporter interface {
	Fail(pkg PackageRef, format string, args ...any)
	Failed() bool
	Adopt(adoption Adoption)
}

func LibraryKindInfo(extraMergeable ...string) rule.KindInfo {
	info := rule.KindInfo{
		MatchAttrs:    []string{"srcs"},
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"srcs": true,
			"deps": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
	for _, attr := range extraMergeable {
		info.MergeableAttrs[attr] = true
	}
	return info
}

func fileBuildPath(f *rule.File) string {
	name := "BUILD.bazel"
	if f.Path != "" {
		name = filepath.Base(f.Path)
	}
	return manifestPath(f.Pkg, name)
}

func OriginalKinds(args language.GenerateArgs, kinds map[string]rule.KindInfo) (restore func()) {
	c := withFolderKinds(args.Config, args.Rel)
	return replaceKinds(c, args.File, kinds, func(written, original string) string {
		if foreign, taken := foreignKind(c, args.File, written); taken {
			return foreign
		}
		return original
	})
}

func UnmapKinds(c *config.Config, file *rule.File, kinds map[string]rule.KindInfo) (restore func()) {
	if file != nil {
		c = withFolderKinds(c, file.Pkg)
	}
	return replaceKinds(c, file, kinds, func(_, original string) string { return original })
}

func UnmapMacros(c *config.Config, file *rule.File, kinds map[string]rule.KindInfo) (restore func()) {
	if c == nil {
		return func() {}
	}
	c = c.Clone()
	c.AliasMap = nil
	return UnmapKinds(c, file, kinds)
}

func replaceKinds(c *config.Config, file *rule.File, kinds map[string]rule.KindInfo, choose func(written, original string) string) (restore func()) {
	if file == nil || c == nil {
		return func() {}
	}
	unmapped := originalKind(c, kinds)
	written := file.Rules
	file.Rules = slices.Clone(written)
	for i, r := range written {
		wrapped := unaliased(c, r.Kind())
		kind, ok := unmapped(wrapped)
		if !ok {
			kind = plainKind(c.KindMap, wrapped)
			if _, ok = kinds[kind]; !ok && wrapped != r.Kind() {
				kind = r.Kind()
			}
		}
		if ok && (r.ShouldKeep() || !convertedKind(c, r.Kind())) {
			kind = choose(r.Kind(), kind)
		}
		if kind != r.Kind() {
			file.Rules[i] = withKind(r, kind)
		}
	}
	return func() { file.Rules = written }
}

func convertedKind(c *config.Config, kind string) bool {
	_, aliased := c.AliasMap[kind]
	return c.MapsKinds && !aliased && mappedKind(c.KindMap, kind) != kind
}

func unaliased(c *config.Config, kind string) string {
	if wrapped, aliased := c.AliasMap[kind]; aliased {
		return wrapped
	}
	return kind
}

func plainKind(kindMap map[string]config.MappedKind, written string) string {
	kinds := registeredKinds()
	plain, found := written, false
	for kind := range kindMap {
		if _, registered := kinds[kind]; !registered && isWrapper(kindMap, kind) || found && kind >= plain {
			continue
		}
		if mappedKind(kindMap, kind) == written {
			plain, found = kind, true
		}
	}
	return plain
}

func isWrapper(kindMap map[string]config.MappedKind, kind string) bool {
	for from, mapped := range kindMap {
		if from != kind && mapped.KindName == kind {
			return true
		}
	}
	return false
}

func withKind(r *rule.Rule, kind string) *rule.Rule {
	same := *r
	same.SetKind(kind)
	return &same
}

func mappedKind(kindMap map[string]config.MappedKind, kind string) string {
	if mapped, ok := finalMapping(kindMap, kind); ok {
		return mapped.KindName
	}
	return kind
}

func finalMapping(kindMap map[string]config.MappedKind, kind string) (last config.MappedKind, found bool) {
	for seen := make(map[string]bool); !seen[kind]; {
		seen[kind] = true
		if mapped, ok := kindMap[kind]; ok {
			kind, last, found = mapped.KindName, mapped, true
		}
	}
	return last, found
}

const heldNameAttr = "dx_held_name"

func HeldName(r *rule.Rule) bool { return r.PrivateAttr(heldNameAttr) != nil }

func hold(r *rule.Rule) *rule.Rule {
	r.SetPrivateAttr(heldNameAttr, true)
	return r
}

type NameTakenNotice struct {
	Path     string `json:"path"`
	Language string `json:"language"`
	Message  string `json:"message"`
}

var namesTaken, macroNamesTaken noticeQueue[NameTakenNotice]

func compareNamesTaken(a, b NameTakenNotice) int {
	return cmp.Or(cmp.Compare(a.Path, b.Path), cmp.Compare(a.Language, b.Language), cmp.Compare(a.Message, b.Message))
}

func TakeNamesTaken() []NameTakenNotice {
	for _, taken := range TakeNamesOfMappedMacros() {
		namesTaken.add(taken)
	}
	return namesTaken.take(compareNamesTaken)
}

func TakeNamesOfMappedMacros() []NameTakenNotice {
	return macroNamesTaken.take(compareNamesTaken)
}

func YieldClaims(args language.GenerateArgs, languageName string, claimants []Claimant) []Claimant {
	planned := make(map[string]Claimant, len(claimants))
	for _, c := range claimants {
		if c.Yield == nil {
			planned[c.Name] = c
		}
	}
	kept := make([]Claimant, 0, len(claimants))
	for _, c := range claimants {
		if c.Yield != nil {
			if holder := cmp.Or(c.Blocked, nameHolder(args, c, planned)); holder != "" {
				namesTaken.add(NameTakenNotice{Path: c.Source, Language: languageName, Message: c.lost() + ": " + holder})
				c.Yield()
				continue
			}
			planned[c.Name] = c
		}
		kept = append(kept, c)
	}
	return kept
}

func (c Claimant) lost() string {
	text := fmt.Sprintf("%s gets no %s %q", c.Source, c.Kind, c.Name)
	if c.Test != nil {
		text += fmt.Sprintf(" and no %s %q", c.Test.Kind(), c.Test.Name())
	}
	if c.Sole {
		text += " and is in no other target"
	}
	return text
}

func nameHolder(args language.GenerateArgs, c Claimant, planned map[string]Claimant) string {
	named := func(r *rule.Rule) bool { return r.Name() == c.Name }
	var written []*rule.Rule
	if args.File != nil {
		written = args.File.Rules
	}
	holder := c.Holder
	if i := slices.IndexFunc(args.OtherGen, named); holder == nil && i >= 0 {
		holder = args.OtherGen[i]
	}
	if other, taken := planned[c.Name]; taken && !slices.Contains(written, holder) {
		return fmt.Sprintf("generated %s %q (%s) has that name; rename one of the files", other.Kind, other.Name, other.Source)
	}
	if i := slices.IndexFunc(written, named); holder == nil && i >= 0 {
		if kind := written[i].Kind(); kind != c.Kind && !slices.Contains(c.Kinds, kind) {
			holder = written[i]
		}
	}
	if holder == nil {
		return ""
	}
	if !slices.Contains(written, holder) {
		return fmt.Sprintf("generated %s %q has that name; rename one of the files", holder.Kind(), holder.Name())
	}
	if !lostSources(args, holder) {
		hold(holder)
	}
	return fmt.Sprintf("existing %s %q in %s has that name; rename or delete it to get the target", holder.Kind(), holder.Name(), fileBuildPath(args.File))
}

func lostSources(args language.GenerateArgs, r *rule.Rule) bool {
	srcs := ruleSources(args.File, r)
	return len(srcs) > 0 && AllMatch(srcs, NewEntries(args, nil).Gone)
}

func RunsOther(args language.GenerateArgs, kind, name, src string) *rule.Rule {
	existing := ExistingRule(args.File, kind, name)
	if existing == nil || existing.ShouldKeep() {
		return nil
	}
	srcs := LocalSources(args.File, existing, "main")
	if len(srcs) == 0 || slices.Contains(srcs, src) || lostSources(args, existing) {
		return nil
	}
	return hold(existing)
}

func BinaryMain(file *rule.File, r *rule.Rule) []string {
	if main := LocalSources(file, r, "main"); len(main) > 0 {
		return main
	}
	return LocalSources(file, r, "srcs")
}

func OwnMain(args language.GenerateArgs, kinds map[string]rule.KindInfo, r *rule.Rule, src string, isEntry func(name string) bool) (holder *rule.Rule, covered bool) {
	if !HasOwnMain(args, kinds, r, isEntry) {
		return nil, false
	}
	srcs := BinaryMain(args.File, r)
	if len(srcs) == 0 || slices.Contains(srcs, src) {
		return nil, true
	}
	return hold(r), false
}

func WithoutRules(args language.GenerateArgs, goes func(*rule.Rule) bool) language.GenerateArgs {
	if args.File == nil {
		return args
	}
	removed := RemovedRules(args)
	file := *args.File
	file.Rules = slices.DeleteFunc(slices.Clone(file.Rules), func(r *rule.Rule) bool {
		return ExistingRule(&rule.File{Rules: removed}, r.Kind(), r.Name()) != nil || !r.ShouldKeep() && !HeldName(r) && goes(r)
	})
	args.File = &file
	return args
}

func WithoutStale(args language.GenerateArgs, kinds map[string]rule.KindInfo, owns func(*rule.Rule) bool) language.GenerateArgs {
	if args.File == nil {
		return args
	}
	goes := staleRule(args, kinds, owns)
	return WithoutRules(args, func(r *rule.Rule) bool { return goes(r) || goesInOtherWebLanguage(args, kinds, r) })
}

func staleRule(args language.GenerateArgs, kinds map[string]rule.KindInfo, owns func(*rule.Rule) bool) func(*rule.Rule) bool {
	stale := staleOwned(args, kinds, owns)
	return func(r *rule.Rule) bool { return stale(r, false) && !survivesEmpty(r, kinds[r.Kind()]) }
}

func CheckClaims(file *rule.File, other []*rule.Rule, claimants []Claimant) error {
	byName := make(map[string][]Claimant, len(claimants))
	order := make([]string, 0, len(claimants))
	for _, c := range claimants {
		if _, ok := byName[c.Name]; !ok {
			order = append(order, c.Name)
		}
		byName[c.Name] = append(byName[c.Name], c)
	}
	existing := make(map[string]string)
	fromOther := make(map[string]*rule.Rule)
	if file != nil {
		for _, r := range file.Rules {
			existing[r.Name()] = r.Kind()
		}
	}
	for _, r := range other {
		existing[r.Name()] = r.Kind()
		fromOther[r.Name()] = r
	}
	for _, name := range order {
		claims := byName[name]
		have, handwritten := existing[name]
		if len(claims) > 1 {
			all := make([]string, 0, len(claims)+1)
			for _, c := range claims {
				all = append(all, c.Source)
			}
			if handwritten {
				all = append(all, "handwritten:"+have+":"+name)
			}
			return &CollisionError{Name: name, Claimants: all}
		}
		if !handwritten {
			continue
		}
		c := claims[0]
		if have != c.Kind && !slices.Contains(c.Kinds, have) {
			buildFile := ""
			if by := fromOther[name]; by != nil {
				if srcs := slices.Compact(ruleSources(nil, by)); len(srcs) == 1 {
					have += "(" + srcs[0] + ")"
				}
			} else if file != nil {
				buildFile = fileBuildPath(file)
			}
			return fmt.Errorf("%s", ClaimError(name, c.Kind, c.Source, have, buildFile))
		}
	}
	return nil
}

func CustomRunnerTests(file *rule.File, other []*rule.Rule, kind string, generated ...string) map[string]bool {
	names := make(map[string]bool)
	check := func(r *rule.Rule) {
		if runner := r.AttrString("runner"); r.Kind() == kind && runner != "" && !slices.Contains(generated, runner) {
			names[r.Name()] = true
		}
	}
	if file != nil {
		for _, r := range file.Rules {
			check(r)
		}
	}
	for _, r := range other {
		check(r)
	}
	return names
}

func MergeStaleOwned(args language.GenerateArgs, result language.GenerateResult, kinds map[string]rule.KindInfo, owns func(*rule.Rule) bool, written ...*rule.Rule) language.GenerateResult {
	desired, renewed := make(map[string]bool, len(result.Gen)), make(map[string]bool, len(result.Gen))
	for _, r := range result.Gen {
		desired[r.Kind()+"\x00"+r.Name()], renewed[r.Name()] = true, true
	}
	if args.File == nil {
		return result
	}
	stale := staleOwned(args, kinds, owns)
	for _, existing := range args.File.Rules {
		if !desired[existing.Kind()+"\x00"+existing.Name()] && stale(existing, renewed[existing.Name()]) {
			result.Empty = append(result.Empty, rule.NewRule(existing.Kind(), existing.Name()))
		}
	}
	return dropOrphans(args, result, kinds, written)
}

func staleOwned(args language.GenerateArgs, kinds map[string]rule.KindInfo, owns func(*rule.Rule) bool) func(r *rule.Rule, renewed bool) bool {
	entries := NewEntries(args, kinds)
	consumesGenerated, consumesUndeclared := ConsumesGenerated(args), consumesUndeclared(args, kinds)
	return func(r *rule.Rule, renewed bool) bool {
		if _, owned := kinds[r.Kind()]; !owned || HeldName(r) {
			return false
		}
		if hasExcludedSource(args, r) || HasComputedSources(r) || consumesGenerated(r) || consumesUndeclared(r) {
			return false
		}
		return (owns == nil || owns(r)) && (renewed || !entries.outlivesSources(r)) && !entries.BuiltByMacro(r)
	}
}

func (e *Entries) BuiltByMacro(r *rule.Rule) bool {
	owners := FileOwners(e.args, e.kinds)
	built := owners.builtBeside(r.Name())
	named := func(attr string) bool { return len(stringsIn(r.Attr(attr))) > 0 }
	if len(ruleSources(e.args.File, r)) == 0 && !slices.ContainsFunc(slices.Collect(maps.Keys(e.kinds[r.Kind()].NonEmptyAttrs)), named) {
		maps.Copy(built, owners.filled[r.Name()])
	}
	return slices.ContainsFunc(slices.Collect(maps.Keys(built)), func(file string) bool { return !e.Gone(file) })
}

func WithoutBuiltByMacro(args language.GenerateArgs, kinds map[string]rule.KindInfo, result language.GenerateResult) language.GenerateResult {
	entries := NewEntries(args, kinds)
	result.Empty = slices.DeleteFunc(result.Empty, func(empty *rule.Rule) bool {
		renewed := slices.ContainsFunc(result.Gen, func(r *rule.Rule) bool { return r.Name() == empty.Name() })
		existing := ExistingRule(args.File, empty.Kind(), empty.Name())
		return !renewed && existing != nil && entries.BuiltByMacro(existing)
	})
	return result
}

func HasComputedSources(r *rule.Rule) bool {
	for _, attr := range r.AttrKeys() {
		if !strings.HasSuffix(attr, "srcs") && !strings.HasSuffix(attr, "hdrs") {
			continue
		}
		if _, literal := r.Attr(attr).(*build.ListExpr); !literal {
			return true
		}
	}
	return false
}

func hasExcludedSource(args language.GenerateArgs, r *rule.Rule) bool {
	return slices.ContainsFunc(ruleSources(args.File, r), func(src string) bool { return excludedSource(args, src) })
}

func excludedSource(args language.GenerateArgs, src string) bool {
	name, local := LocalSource(args.Rel, src)
	return local && Excluded(args.Config, path.Join(args.Rel, name))
}

func FormatMatches(matches []resolve.FindResult) string {
	return "[" + JoinMatches(matches) + "]"
}

func JoinMatches(matches []resolve.FindResult) string {
	labels := make([]string, 0, len(matches))
	for _, match := range matches {
		labels = append(labels, match.Label.String())
	}
	sort.Strings(labels)
	return strings.Join(labels, ", ")
}

type SingleFileSpec struct {
	LanguageName string
	LibraryKind  string
	IsSource     func(name string) bool
	TargetName   func(name string) (string, error)
	ParseImports func(content []byte, dir string) []ImportRef
	IsStdLib     func(name string) bool
	Candidates   func(name string) []string
	Wrap         func(imports []ImportRef) any
}

func (spec SingleFileSpec) parseRefs(args language.GenerateArgs, src string, content []byte) []ImportRef {
	refs := spec.ParseImports(content, path.Dir(path.Join(args.Rel, src)))
	if script := scriptBeside(args, src); script != "" {
		own := path.Join(args.Rel, strings.TrimSuffix(src, path.Ext(src)))
		for i := range refs {
			if ref := &refs[i]; ref.Relative && ref.Root == own && ref.Ext == "" && ref.ModuleExt == "" {
				ref.ModuleExt = path.Ext(script)
			}
		}
	}
	return refs
}

func (spec SingleFileSpec) unresolvedRefs(args language.GenerateArgs, refs []ImportRef) []ImportRef {
	var out []ImportRef
	seen := make(map[refKey]bool)
	for _, ref := range refs {
		key := refKey{ref.Root, ref.ModuleExt, ref.Relative}
		if seen[key] || (!ref.Relative && skipStdLib(args, spec.LanguageName, spec.IsStdLib, spec.Candidates, ref.Root)) {
			continue
		}
		seen[key] = true
		out = append(out, ref)
	}
	SortRefs(out)
	return out
}

func MappedByOverride(c *config.Config, lang, name string) bool {
	return mappedByOverride(c, lang, nil, name)
}

func mappedByOverride(c *config.Config, lang string, candidates func(string) []string, name string) bool {
	if c == nil || c.Exts["_resolve"] == nil {
		return false
	}
	names := []string{name}
	if candidates != nil {
		names = append(names, candidates(name)...)
	}
	for _, n := range names {
		if _, found := FindRuleWithOverride(c, resolve.ImportSpec{Lang: lang, Imp: n}, lang); found {
			return true
		}
	}
	return false
}

func skipStdLib(args language.GenerateArgs, lang string, isStdLib func(string) bool, candidates func(string) []string, name string) bool {
	return isStdLib != nil && isStdLib(name) && !mappedByOverride(args.Config, lang, candidates, name)
}

func GenerateSingleFile(args language.GenerateArgs, kinds map[string]rule.KindInfo, spec SingleFileSpec, rep Reporter) language.GenerateResult {
	rep.Adopt(spec.adoption(args, kinds))
	var sources []string
	for _, name := range args.RegularFiles {
		if spec.IsSource(name) {
			sources = append(sources, name)
		}
	}
	owners := FileOwners(args, kinds)
	sources = slices.DeleteFunc(sources, func(src string) bool {
		name, err := spec.TargetName(src)
		split := owners.Of(src)
		return err == nil && slices.ContainsFunc(split, Owner.Ours) &&
			!slices.ContainsFunc(split, func(o Owner) bool { return o.Ours() && o.Name == name })
	})
	sort.Strings(sources)
	if len(sources) == 0 {
		return MergeStaleOwned(args, language.GenerateResult{}, kinds, singleFileOwns(args, nil))
	}
	type plan struct {
		name    string
		src     string
		imports []ImportRef
	}
	var plans []plan
	for _, src := range sources {
		content, err := ReadText(filepath.Join(args.Dir, src))
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", spec.LanguageName, args.Rel, src, err)
			continue
		}
		name, err := spec.TargetName(src)
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
			continue
		}
		plans = append(plans, plan{name: name, src: src, imports: spec.unresolvedRefs(args, spec.parseRefs(args, src, content))})
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	claimants := make([]Claimant, 0, len(plans))
	for _, p := range plans {
		claimants = append(claimants, Claimant{Name: p.name, Source: p.src, Kind: spec.LibraryKind})
	}
	left := WithoutStale(args, kinds, singleFileOwns(args, nil))
	if err := CheckClaims(left.File, args.OtherGen, claimants); err != nil {
		rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	for _, p := range plans {
		r := rule.NewRule(spec.LibraryKind, p.name)
		r.SetAttr("srcs", []string{p.src})
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, spec.Wrap(append([]ImportRef(nil), p.imports...)))
	}
	MarkFixtureTestonly(args, result.Gen...)
	generated := make(map[string]bool, len(plans))
	for _, p := range plans {
		generated[p.name] = true
	}
	return MergeStaleOwned(args, result, kinds, singleFileOwns(args, generated))
}

func singleFileOwns(args language.GenerateArgs, generated map[string]bool) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool { return generated[r.Name()] || !HasSourceOnDisk(args, r) }
}

var utf8BOM = []byte{0xEF, 0xBB, 0xBF}

var utf16Marks = map[string]string{"\xff\xfe": "utf-16le", "\xfe\xff": "utf-16be"}

func StripBOM(content []byte) []byte {
	return bytes.TrimPrefix(content, utf8BOM)
}

func ReadSource(path string) ([]byte, error) {
	if err := CheckRegular(path); err != nil {
		return nil, err
	}
	content, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	return StripBOM(content), nil
}

func ReadText(path string) ([]byte, error) {
	content, err := ReadSource(path)
	if err != nil {
		return nil, err
	}
	for mark, label := range utf16Marks {
		if text, ok := bytes.CutPrefix(content, []byte(mark)); ok {
			encoding, _ := charset.Lookup(label)
			return encoding.NewDecoder().Bytes(text)
		}
	}
	return content, nil
}

func ReadOptionalText(path string) ([]byte, error) {
	return optional(ReadText(path))
}

func ReadOptional(path string) ([]byte, error) {
	return optional(ReadSource(path))
}

func optional(content []byte, err error) ([]byte, error) {
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	return content, err
}

type FailFunc = func(pkg PackageRef, format string, args ...any)

func ReportUnread(languageName, pkg, file string, err error) {
	FailRead(func(ref PackageRef, format string, args ...any) {
		Errors.Add(GenerationError{Language: languageName, Package: ref, Message: fmt.Sprintf(format, args...)})
	}, languageName, pkg, file, err)
}

func FailRead(fail FailFunc, languageName, pkg, file string, err error) {
	fail(InPackage(pkg), "%s: %s: read %s: %v", languageName, pkg, file, err)
}

var noted sync.Map

func NoteSkipped(languageName, name string, err error) {
	if errors.Is(err, fs.ErrNotExist) {
		return
	}
	note := fmt.Sprintf("%s: skipped %s: %v\n", languageName, name, err)
	if _, repeated := noted.LoadOrStore(note, true); !repeated {
		fmt.Fprint(os.Stderr, note)
	}
}

func ReadReported(fail FailFunc, languageName, dir, pkg, file string) ([]byte, bool) {
	content, err := ReadOptional(filepath.Join(dir, filepath.FromSlash(file)))
	if err != nil {
		FailRead(fail, languageName, pkg, file, err)
	}
	return content, content != nil
}

type ManifestError struct {
	Path string
	Err  error
}

func (e *ManifestError) Error() string {
	return fmt.Sprintf("cannot read the manifest: %v; make this file readable or correct it, then run Gazelle again (%s)", pathCause(e.Err), e.Path)
}

func (e *ManifestError) Unwrap() error { return e.Err }

func (e *ManifestError) Package() PackageRef { return InPackage(packageDir(e.Path)) }

func FailManifest(rep Reporter, err error) {
	pkg := UnknownPackage
	if manifest := (*ManifestError)(nil); errors.As(err, &manifest) {
		pkg = manifest.Package()
	}
	rep.Fail(pkg, "%v", err)
}

func ReadManifest(repoRoot, rel string, parse func(content []byte) error) error {
	content, err := ReadOptional(filepath.Join(repoRoot, filepath.FromSlash(rel)))
	if err == nil && content != nil {
		err = parse(content)
	}
	if err != nil {
		return &ManifestError{Path: rel, Err: err}
	}
	return nil
}

func ReadImports(args language.GenerateArgs, languageName string, files []string, parse func(content []byte) []string, rep Reporter) []string {
	names := make(map[string]bool)
	for _, file := range files {
		content, err := ReadText(filepath.Join(args.Dir, filepath.FromSlash(file)))
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", languageName, args.Rel, file, err)
			continue
		}
		for _, name := range parse(content) {
			names[name] = true
		}
	}
	return slices.Sorted(maps.Keys(names))
}

type ParsedSource struct {
	Package    string
	Packages   []string
	PackageErr error
	Main       bool
	Tests      bool
	MainClass  string
	Launchable []string
	Imports    []string
	Facts      any
	API        SourceAPI
	Facade     bool
	FacadeName string

	ImportScope

	Definitions []string
	TestHelper  bool
	TestCases   bool
	Benchmarks  bool
	TestClasses []string
	Scans       []string
	Expects     bool

	PackageObject *ParsedSource
	GlobalUsings  bool
}

func (p ParsedSource) in(dir string) ParsedSource {
	if object := p.PackageObject; object != nil && object.Package[strings.LastIndexByte(object.Package, '.')+1:] == filepath.Base(dir) {
		return *object
	}
	return p
}

type SingleDirSpec struct {
	MixedPackages bool
	Android       bool
	LanguageName  string
	LibraryKind   string
	AltKinds      []string
	Kinds         map[string]rule.KindInfo
	IsSource      func(name string) bool
	IsHeader      func(name string) bool
	IsMainFile    func(name string) bool
	IsEntryFile   func(name string) bool
	DirName       func(dir string) (string, error)
	NameSuffix    string
	RootHint      func(args language.GenerateArgs) string
	Parse         func(content []byte) ParsedSource
	ParseAt       func(name string, content []byte) ParsedSource
	DefinesMain   func(content []byte) bool
	MainRule      string
	ParseImports  func(content []byte) []string
	IsStdLib      func(name string) bool
	Candidates    func(name string) []string
	OrderSrcs     func(name string, sources []string, contents map[string][]byte, parsed map[string]ParsedSource) ([]string, error)
	MakeRule      func(name string, sources []string, headers []string) *rule.Rule
	Extend        func(r *rule.Rule, files []string, contents map[string][]byte) error
	Wrap          func(imports []string) any
	WrapFiles     func(files, imports []string) any
	Mentions      func(content []byte) []string
	Siblings      func(content []byte) map[string]string
	Declares      func(content []byte) string
	Tests         *TestSpec
	SharedTests   map[string]bool
	Binaries      *BinarySpec
	Parsed        map[string]ParsedSource
	Friends       bool
	Stale         func(r *rule.Rule) bool
	Globals       map[string]ParsedSource
}

func (spec SingleDirSpec) parseSource(content []byte, main bool) ParsedSource {
	if spec.Parse != nil {
		src := spec.Parse(content)
		src.Main = main && src.Main
		return src
	}
	return ParsedSource{Main: main && spec.DefinesMain(content), Imports: spec.ParseImports(content)}
}

func (spec SingleDirSpec) parseFile(name string, content []byte) ParsedSource {
	main := spec.IsMainFile == nil || spec.IsMainFile(name)
	var parsed ParsedSource
	if spec.ParseAt != nil {
		parsed = spec.ParseAt(name, content)
		parsed.Main = main && parsed.Main
	} else {
		parsed = spec.parseSource(content, main)
	}
	parsed.Main = parsed.Main || spec.IsEntryFile != nil && spec.IsEntryFile(name)
	return parsed
}

func (spec SingleDirSpec) unresolvedImports(args language.GenerateArgs, imports []string, implicit func(string) bool) []string {
	var out []string
	for _, root := range imports {
		if slices.Contains(out, root) || skipStdLib(args, spec.LanguageName, spec.IsStdLib, spec.Candidates, root) ||
			implicit != nil && implicit(root) {
			continue
		}
		out = append(out, root)
	}
	sort.Strings(out)
	return out
}

func (spec SingleDirSpec) libraryImports(args language.GenerateArgs, raw []string) (imports []string, android bool) {
	fromSDK := func(root string, isSDK func(string) bool) bool {
		return spec.Android && isSDK(root) && !mappedByOverride(args.Config, spec.LanguageName, spec.Candidates, root)
	}
	android = slices.ContainsFunc(raw, func(root string) bool { return fromSDK(root, IsAndroidSDKPlatform) })
	return spec.unresolvedImports(args, raw, func(root string) bool {
		return android && fromSDK(root, IsAndroidPlatformImport)
	}), android
}

func (spec SingleDirSpec) wrap(files, imports []string, scope ImportScope) any {
	if spec.WrapFiles != nil {
		return spec.WrapFiles(files, imports)
	}
	wrapped := spec.Wrap(imports)
	if set, ok := wrapped.(ImportSet); ok {
		set.ImportScope = scope
		return set
	}
	return wrapped
}

type plannedRule struct {
	name    string
	src     string
	rule    *rule.Rule
	kinds   []string
	imports any
	holder  *rule.Rule

	inLibrary bool
}

func GenerateSingleDir(args language.GenerateArgs, kinds map[string]rule.KindInfo, spec SingleDirSpec, rep Reporter) language.GenerateResult {
	spec.Kinds = kinds
	rep.Adopt(spec.adoption(args, kinds))
	var sources []string
	var headers []string
	var tests []string
	for _, name := range args.RegularFiles {
		test := spec.Tests != nil && spec.Tests.IsSource(name) && (spec.Tests.HoldsTests == nil || spec.Tests.HoldsTests(name))
		if test {
			tests = append(tests, name)
		}
		switch {
		case test && !spec.SharedTests[name]:
		case spec.IsSource(name):
			sources = append(sources, name)
		case spec.IsHeader != nil && spec.IsHeader(name):
			headers = append(headers, name)
		}
	}
	libName := sync.OnceValue(func() string {
		name, err := dirLibraryName(args, spec)
		if err != nil {
			return ""
		}
		return name
	})
	owners := FileOwners(args, kinds)
	binaries := make(generatedBinaries)
	if spec.Binaries != nil {
		binaries = spec.generatedBinaries(args, kinds)
	}
	if len(sources) > 0 || len(headers) > 0 || len(binaries) > 0 {
		tests := generatedTestNames(args.File, spec.Tests)
		elsewhere := func(o Owner) bool {
			_, managed := kinds[o.Kind]
			switch {
			case !o.Ours():
				return false
			case !managed:
				return true
			case o.Attr == "main" && o.Kind != spec.LibraryKind && !spec.binaryKind(o.Kind):
				return false
			case spec.Tests == nil && strings.HasSuffix(o.Kind, "_test"):
				return false
			case spec.Tests != nil && spec.Tests.generatedKind(o.Kind):
				return !tests[o.Name]
			case spec.binaryKind(o.Kind):
				return !binaries.named(o.Name)
			}
			return o.Name != libName()
		}
		claimed := func(file string) bool {
			return !foreignName(file) && (!owners.placeable(file) || slices.ContainsFunc(owners.Of(file), elsewhere))
		}
		maps.DeleteFunc(binaries, func(src string, _ ExistingBinary) bool { return claimed(src) })
		listed := func(file string) bool {
			return slices.ContainsFunc(owners.Of(file), func(o Owner) bool {
				return o.Ours() && o.Kind == spec.LibraryKind && o.Name == libName()
			})
		}
		shared := func(file string) bool {
			return listed(file) && owners.placeable(file) && !slices.ContainsFunc(owners.Of(file), func(o Owner) bool {
				return elsewhere(o) && o.Kind != spec.LibraryKind
			})
		}
		files := withoutGlobals(slices.Concat(sources, headers), spec.Globals)
		written := slices.ContainsFunc(files, func(file string) bool { return claimed(file) && shared(file) }) &&
			!slices.ContainsFunc(files, func(file string) bool { return !claimed(file) && !listed(file) })
		gone := func(file string) bool {
			if _, global := spec.Globals[file]; global {
				return claimed(file) && !listed(file)
			}
			return written || claimed(file) && !shared(file)
		}
		sources = slices.DeleteFunc(sources, gone)
		headers = slices.DeleteFunc(headers, gone)
	}
	globals := spec.globalSources(sources)
	if len(withoutGlobals(sources, spec.Globals)) == 0 && len(tests) > 0 {
		sources = nil
	}
	sort.Strings(sources)
	sort.Strings(headers)
	sort.Strings(tests)
	left := handwrittenLibraryTests(args, spec, libName)
	tests = slices.DeleteFunc(tests, func(src string) bool {
		name, err := spec.Tests.Name(src)
		return err == nil && left[name]
	})
	testOwns := ownsGeneratedTest(args, kinds, spec.Tests)
	if len(left) > 0 {
		generated := testOwns
		testOwns = func(r *rule.Rule) bool { return !left[r.Name()] && generated(r) }
	}
	if len(sources) == 0 && len(headers) == 0 && len(tests) == 0 {
		owns := OwnsByName(args, "")
		if testOwns != nil {
			byName := owns
			owns = func(r *rule.Rule) bool { return testOwns(r) && byName(r) }
		}
		return MergeStaleOwned(args, language.GenerateResult{}, kinds, withoutNestedSources(args, spec.Stale, spec.ownsBinaries(args, kinds, dirLibrary{}, binaries, owns)))
	}
	hasLib := len(sources) > 0 || len(headers) > 0
	var lib dirLibrary
	if hasLib {
		var ok bool
		lib, ok = generateDirLibrary(args, spec, owners, sources, headers, binaries, rep)
		if !ok {
			return language.GenerateResult{}
		}
		hasLib = !lib.empty
	}
	lib.globals = globals
	owned := make(map[string]bool)
	var named []*rule.Rule
	if spec.Tests != nil {
		owned = testOwners(args, owners, spec.Tests, tests)
		for _, src := range tests {
			if name, err := spec.Tests.Name(src); err == nil && !owned[src] {
				named = append(named, rule.NewRule(spec.Tests.Kind, name))
			}
		}
	}
	entries := NewEntries(args, kinds)
	generatedLib := ""
	if hasLib {
		generatedLib = lib.name
	}
	owns := OwnsByName(args, generatedLib)
	if testOwns != nil {
		byName := owns
		owns = func(r *rule.Rule) bool { return testOwns(r) && byName(r) }
	}
	if lib.empty {
		inner := owns
		owns = func(r *rule.Rule) bool {
			return entries.brokenLibrary(r, spec.LibraryKind, lib.name) || inner(r)
		}
	}
	owns = withoutNestedSources(args, spec.Stale, spec.ownsBinaries(args, kinds, lib, binaries, owns))
	remaining := WithoutStale(args, kinds, func(r *rule.Rule) bool {
		return !binaries.named(r.Name()) && owns(r)
	})
	var plans []plannedRule
	for _, main := range lib.mains {
		var r, holder *rule.Rule
		var err error
		var names []string
		var scope ImportScope
		if spec.Binaries.MainClass {
			r, holder = spec.makeClassBinary(args, remaining, entries, lib, main, named)
		} else {
			r, holder, err = spec.makeBinary(args, remaining, lib, main, binaries, named)
			names = spec.unresolvedImports(args, UnionStrings(spec.Binaries.imports(main.src, main.parsed), spec.globalImports(globals)), nil)
			scope = main.parsed.ImportScope
		}
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %s: %v", spec.LanguageName, args.Rel, main.src, err)
			continue
		}
		if r == nil {
			continue
		}
		named = append(named, r)
		imports := spec.wrap([]string{main.src}, names, scope)
		if set, ok := imports.(ImportSet); ok {
			set.Optional = binaries[main.src].optionalImports()
			imports = set
		}
		plans = append(plans, plannedRule{
			name:    r.Name(),
			src:     main.src,
			rule:    r,
			kinds:   append([]string{spec.MainRule}, spec.Binaries.AltKinds...),
			imports: imports,
			holder:  holder,

			inLibrary: spec.Binaries.staysInLibrary(main.src, main.parsed),
		})
	}
	planned := len(plans)
	if spec.Tests != nil {
		for _, src := range tests {
			if owned[src] {
				continue
			}
			testName, err := spec.Tests.Name(src)
			if err != nil {
				rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
				continue
			}
			content, err := ReadText(filepath.Join(args.Dir, src))
			if err != nil {
				rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", spec.LanguageName, args.Rel, src, err)
				continue
			}
			parsed := spec.parseSource(content, false)
			if spec.Parsed != nil {
				spec.Parsed[filepath.Join(args.Dir, src)] = parsed
			}
			r, err := spec.Tests.makeRule(testName, src, content, parsed)
			if err != nil {
				rep.Fail(InPackage(args.Rel), "%s: %s: %s: %v", spec.LanguageName, args.Rel, src, err)
				continue
			}
			if runElsewhere(args, spec, owners, r, src) {
				continue
			}
			names := spec.Tests.imports(src, parsed)
			if len(globals) > 0 {
				names = UnionStrings(names, spec.globalImports(globals))
				r.SetAttr("srcs", UnionStrings([]string{src}, globals))
			}
			plans = append(plans, plannedRule{
				name:    testName,
				src:     src,
				rule:    r,
				kinds:   append([]string{spec.Tests.Kind}, spec.Tests.AltKinds...),
				imports: spec.wrap([]string{src}, spec.unresolvedImports(args, names, spec.Tests.IsImplicit), spec.Tests.scope(parsed)),
			})
		}
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	var claimants []Claimant
	if hasLib {
		claimants = append(claimants, Claimant{Name: lib.name, Source: args.Rel, Kind: lib.kind, Kinds: append([]string{spec.LibraryKind}, spec.AltKinds...)})
	}
	yielded := make(map[*rule.Rule]bool)
	for i, p := range plans {
		c := Claimant{Name: p.name, Source: path.Join(args.Rel, p.src), Kind: p.rule.Kind(), Kinds: p.kinds, Holder: p.holder}
		if i < planned && binaries[p.src].Rule == nil {
			c.Yield = func() { yielded[p.rule] = true }
			c.Sole = !p.inLibrary
		}
		claimants = append(claimants, c)
	}
	claimants = YieldClaims(remaining, spec.LanguageName, claimants)
	plans = slices.DeleteFunc(plans, func(p plannedRule) bool { return yielded[p.rule] })
	planned -= len(yielded)
	if err := CheckClaims(remaining.File, args.OtherGen, claimants); err != nil {
		rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
		return language.GenerateResult{}
	}
	result := language.GenerateResult{}
	if hasLib {
		MarkFixtureTestonly(args, lib.rule)
		if spec.Binaries != nil {
			MarkProgramLibrary(lib.rule)
		}
		result.Gen = append(result.Gen, lib.rule)
		result.Imports = append(result.Imports, spec.wrap(lib.sources, lib.imports, lib.scope))
	}
	for i, p := range plans {
		if i < planned {
			MarkFixtureTestonly(args, p.rule)
			if hasLib {
				InheritTestonly(args.File, kinds[lib.kind], lib.rule, p.rule)
			}
		} else if hasLib {
			p.rule.SetAttr("deps", []string{":" + lib.name})
		}
		result.Gen = append(result.Gen, p.rule)
		result.Imports = append(result.Imports, p.imports)
	}
	claimed := make(map[string]string, len(claimants))
	for _, c := range claimants {
		claimed[c.Name] = c.Kind
	}
	result = MergeStaleOwned(args, result, kinds, func(r *rule.Rule) bool {
		kind, ok := claimed[r.Name()]
		return ok && kind != r.Kind() || owns(r)
	})
	for _, p := range plans[:planned] {
		dropRemovedDeps(args, p.rule, result.Empty)
	}
	if hasLib && spec.Friends {
		dependents := make([]*rule.Rule, 0, len(plans))
		for _, p := range plans {
			dependents = append(dependents, p.rule)
		}
		setFriends(args, lib.rule, dependents, result.Empty)
	}
	return result
}

func handwrittenLibraryTests(args language.GenerateArgs, spec SingleDirSpec, libName func() string) map[string]bool {
	file := args.File
	if file == nil || spec.Tests == nil {
		return nil
	}
	handwritten := slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == spec.LibraryKind && r.Name() != libName() && HasSourceOnDisk(args, r)
	})
	if !handwritten {
		return nil
	}
	left := make(map[string]bool)
	for _, r := range file.Rules {
		if spec.Tests.generatedTest(r) && HasSourceOnDisk(args, r) {
			left[r.Name()] = true
		}
	}
	return left
}

func withoutNestedSources(args language.GenerateArgs, stale, owns func(*rule.Rule) bool) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		if stale != nil && stale(r) {
			return true
		}
		for _, src := range ruleSources(args.File, r) {
			name, local := LocalSource(args.Rel, src)
			if local && strings.Contains(name, "/") && sourceOnDisk(args.Dir, name) {
				return false
			}
		}
		return owns(r)
	}
}

type dirLibrary struct {
	name    string
	kind    string
	rule    *rule.Rule
	sources []string
	imports []string
	scope   ImportScope
	mains   []mainSource
	empty   bool
	globals []string

	launchable map[string]bool
}

func exportedFiles(file *rule.File) map[string]bool {
	exported := make(map[string]bool)
	if file == nil {
		return exported
	}
	for _, r := range file.Rules {
		if r.Kind() != "exports_files" {
			continue
		}
		for _, arg := range r.Args() {
			build.Walk(arg, func(v build.Expr, _ []build.Expr) {
				if s, ok := v.(*build.StringExpr); ok {
					exported[s.Value] = true
				}
			})
		}
	}
	return exported
}

func dirLibraryName(args language.GenerateArgs, spec SingleDirSpec) (string, error) {
	var name string
	var err error
	if args.Rel != "" {
		name, err = spec.DirName(args.Rel)
	} else {
		var hints []string
		if spec.RootHint != nil {
			hints = append(hints, spec.RootHint(args))
		}
		name, err = PackageTargetName(args, hints...)
	}
	suffix := spec.NameSuffix
	if err == nil && suffix == "" && spec.Kinds != nil {
		suffix = librarySuffix(args, name, spec.LanguageName, spec.Kinds)
	}
	return name + suffix, err
}

func generateDirLibrary(args language.GenerateArgs, spec SingleDirSpec, owners *Owners, sources, headers []string, binaries generatedBinaries, rep Reporter) (dirLibrary, bool) {
	name, err := dirLibraryName(args, spec)
	if err != nil {
		rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
		return dirLibrary{}, false
	}
	var mains []mainSource
	owned := func(file string) bool {
		return slices.ContainsFunc(owners.Of(file), func(o Owner) bool {
			return o.Ours() && o.Kind == spec.MainRule && (o.Attr == "main" || o.Attr == "srcs" && !spec.Binaries.drops(o.Name, file))
		})
	}
	skipped := make(map[string]bool)
	packages := make(map[string]bool)
	seen := make(map[string]bool)
	launchable := make(map[string]bool)
	var scope ImportScope
	contents := make(map[string][]byte, len(sources))
	parsedSources := make(map[string]ParsedSource, len(sources))
	var raw []string
	for _, file := range append(append([]string{}, sources...), headers...) {
		content, readErr := ReadText(filepath.Join(args.Dir, file))
		if readErr != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", spec.LanguageName, args.Rel, file, readErr)
			continue
		}
		parsed := spec.parseFile(file, content).in(filepath.Dir(filepath.Join(args.Dir, file)))
		if parsed.Main {
			if spec.LibraryKind != spec.MainRule && owned(file) && binaries[file].Rule == nil {
				skipped[file] = true
				continue
			}
			if spec.Binaries != nil {
				if parsed.PackageErr != nil {
					rep.Fail(InPackage(args.Rel), "%s: %s: parse package %s: %v", spec.LanguageName, args.Rel, file, parsed.PackageErr)
					continue
				}
				mains = append(mains, mainSource{src: file, content: content, parsed: parsed})
				if !spec.Binaries.staysInLibrary(file, parsed) {
					skipped[file] = true
					continue
				}
			}
		}
		contents[file] = content
		parsedSources[file] = parsed
		for _, class := range parsed.Launchable {
			if class == "" {
				class = spec.fileClass(file)
			}
			launchable[class] = true
		}
		if spec.Parse != nil {
			if parsed.PackageErr != nil {
				rep.Fail(InPackage(args.Rel), "%s: %s: parse package %s: %v", spec.LanguageName, args.Rel, file, parsed.PackageErr)
				continue
			}
			if parsed.Package != "" || brokenContent(content) {
				packages[parsed.Package] = true
			}
			if spec.Parsed != nil {
				spec.Parsed[filepath.Join(args.Dir, file)] = parsed
			}
		}
		scope.merge(parsed, func(root string) bool { return seen[root] })
		for _, root := range parsed.Imports {
			if seen[root] {
				continue
			}
			seen[root] = true
			raw = append(raw, root)
		}
	}
	if rep.Failed() {
		return dirLibrary{}, false
	}
	if len(packages) > 1 && !spec.MixedPackages {
		names := slices.Sorted(maps.Keys(packages))
		rep.Fail(InPackage(args.Rel), "%s: %s: mixed packages %s in one directory; split the directory before adopting generation", spec.LanguageName, args.Rel, strings.Join(names, ", "))
		return dirLibrary{}, false
	}
	imports, android := spec.libraryImports(args, raw)
	if len(skipped) > 0 {
		kept := make([]string, 0, len(sources))
		for _, src := range sources {
			if !skipped[src] {
				kept = append(kept, src)
			}
		}
		sources = kept
	}
	if len(headers) == 0 && (len(sources) == 0 || len(mains) > 0 && len(withoutGlobals(sources, spec.Globals)) == 0) {
		return dirLibrary{name: name, mains: mains, empty: true}, true
	}
	ordered := sources
	if spec.OrderSrcs != nil {
		ordered, err = spec.OrderSrcs(name, sources, contents, parsedSources)
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
			return dirLibrary{}, false
		}
	}
	makeRule := spec.MakeRule
	if makeRule == nil {
		makeRule = func(ruleName string, srcs []string, _ []string) *rule.Rule {
			r := rule.NewRule(spec.LibraryKind, ruleName)
			r.SetAttr("srcs", srcs)
			return r
		}
	}
	lib := makeRule(name, ordered, headers)
	lib.SetKind(spec.LibraryKind)
	if spec.Extend != nil {
		if extendErr := spec.Extend(lib, args.RegularFiles, contents); extendErr != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, extendErr)
			return dirLibrary{}, false
		}
	}
	if android {
		lib.SetAttr("platforms", []string{"android"})
	}
	return dirLibrary{name: name, kind: lib.Kind(), rule: lib, sources: sources, imports: imports, scope: scope, mains: mains, launchable: launchable}, true
}

type ResolveSpec struct {
	TypesConfigs        []string
	LanguageName        string
	WantKind            string
	Attr                string
	BorrowCycle         func(r *rule.Rule, from label.Label, members []label.Label) bool
	CompileDeps         []string
	Associates          bool
	Origins             map[string][]ImportOrigin
	Unqualified         []Unqualified
	Qualified           []string
	DefaultImport       func(name string) string
	SourceSets          SourceSetPicker
	Groups              func(ix *resolve.RuleIndex, dep label.Label) []label.Label
	Unwrap              func(raw any) ([]string, bool)
	UnwrapRefs          func(raw any) ([]ImportRef, bool)
	Peers               []string
	ProvidedBy          []string
	Implicit            []string
	Find                func(c *config.Config, ix *resolve.RuleIndex, ref ImportRef) JSLookup
	IsStdLib            func(name string) bool
	Provided            func(name string) bool
	Candidates          func(name string) []string
	Lookups             func(pkg, name string) []string
	WellKnown           map[string]string
	MarkUsed            func(name string) bool
	SkipDep             func(dep label.Label) bool
	Optional            func(name string) bool
	Derived             map[string]bool
	Reachable           func(dep label.Label) bool
	SharedNames         bool
	OneProvider         bool
	LockedPrefixes      bool
	OwnPackageFirst     bool
	PrefersProject      bool
	ProjectDirs         []string
	StdLibKind          func(name, kind string) bool
	NearestLocked       func(name string) []label.Label
	MacroKinds          []string
	UnnamedKinds        []string
	DerivesNativeDeps   bool
	Derives             func(dep label.Label) bool
	ForeignKinds        []string
	MacroUses           func(library label.Label, deps []label.Label) MacroUse
	External            func(name string) ([]label.Label, string)
	Conjoined           func(name string) bool
	Providers           func(name string) []label.Label
	Referenced          []string
	MissingExternalHint func(pkg, name string) string
	FailConflict        func(from label.Label, name string)
	FailUnresolved      func(from label.Label, name, module, hint string)
	FailAmbiguous       func(from label.Label, name string, matches string)
}

type MacroUse struct{ Named, Unread bool }

type ambiguousImport struct {
	ref     ImportRef
	matches []resolve.FindResult
}

type ownMatches struct {
	first []resolve.FindResult
	peers [][]resolve.FindResult
}

func (m ownMatches) groups() [][]resolve.FindResult {
	if len(m.first) == 0 {
		return m.peers
	}
	return append([][]resolve.FindResult{m.first}, m.peers...)
}

func (m ownMatches) found() bool { return len(m.groups()) > 0 }

func matchedLabels(matches []resolve.FindResult) []label.Label {
	labels := make([]label.Label, 0, len(matches))
	for _, m := range matches {
		labels = append(labels, m.Label)
	}
	return labels
}

func (spec *ResolveSpec) silence() {
	spec.FailConflict = func(label.Label, string) {}
	spec.FailUnresolved = func(label.Label, string, string, string) {}
	spec.FailAmbiguous = func(label.Label, string, string) {}
}

func ResolveSingle(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, raw any, from label.Label, spec ResolveSpec) {
	refs, ok := unwrapRefs(raw, spec)
	if !ok || r.Kind() != spec.WantKind {
		return
	}
	graph := buildGraphOf(c)
	graph.runPending(ix)
	if graph.dropping {
		spec.silence()
	}
	defer KeepComputed(r, from)
	unresolved, failUnresolved := false, spec.FailUnresolved
	spec.FailUnresolved = func(from label.Label, name, module, hint string) {
		unresolved = true
		failUnresolved(from, name, module, hint)
	}
	imported := lookupImports(c, ix, r, refs, from, spec)
	files, stale := plannedRuntimeFiles(c, r)
	imported.deps = slices.Concat(imported.deps, spec.TypesConfigs, files)
	if adopted, isAdopted := adoptionOf(r); isAdopted {
		resolveAdopted(c, r, adopted, from, spec, imported, stale)
		return
	}
	union := UnionLabels(from, r.AttrStrings(spec.Attr), slices.Concat(imported.deps, runtimeData(c, r, spec.Attr, stale), graph.unnamedDeps(r, from, spec)))
	gone := depsOnMissingFolders(c, r.Attr(spec.Attr), from, imported.deps)
	removed := graph.removedDeps(from, r.Attr(spec.Attr))
	if len(gone)+len(removed) > 0 {
		union = slices.DeleteFunc(union, func(dep string) bool { return slices.Contains(gone, dep) || slices.Contains(removed, dep) })
		r.DelAttr(spec.Attr)
		noticeGoneDeps(r, fileBuildPath(&rule.File{Pkg: from.Pkg}), spec, gone)
	}
	if !graph.dropping && !unresolved {
		graph.noticeUnderivedDeps(c, r, from, spec, union)
	}
	var borrow CycleBorrower
	if spec.BorrowCycle != nil {
		borrow = func(members []label.Label) bool { return spec.BorrowCycle(r, from, members) }
	}
	kept := graph.withoutCycles(c, from, union, borrow)
	if spec.Associates {
		var associates []string
		if associates, kept = graph.splitAssociates(r, from, spec.LanguageName+"_library", kept); len(associates) > 0 {
			r.SetAttr(associatesAttr, KeepSelects(from, associates))
		}
		r.DelAttr(spec.Attr)
	}
	if len(kept) > 0 {
		r.SetAttr(spec.Attr, KeepSelects(from, kept))
	}
}

// Why: data also holds what a program reads when it runs, so only a library that is no longer imported or a package that is gone is stale there.
func runtimeData(c *config.Config, r *rule.Rule, attr string, stale func(dep label.Label) bool) []string {
	if attr != "data" {
		return nil
	}
	kinds := buildGraphOf(c).kinds
	var kept []string
	for dep, written := range dependedIn(r, attr) {
		if dep.Repo != "" || !stale(dep) && !isWebLibrary(kinds[dep]) && (kinds[dep] != "" || !undeclaredPackage(c, dep)) {
			kept = append(kept, written)
		}
	}
	return kept
}

func undeclaredPackage(c *config.Config, dep label.Label) bool {
	name, linked := strings.CutPrefix(dep.Name, "node_modules/")
	if !linked {
		return false
	}
	var manifest externalManifest
	err := ReadManifest(c.RepoRoot, path.Join(dep.Pkg, npmManifestFile), func(content []byte) (err error) {
		manifest, err = parseNpmManifest(content, "")
		return err
	})
	return err == nil && (manifest == nil || !MustAs[*npmManifest](manifest).packages[name])
}

func (g *buildGraph) unnamedDeps(r *rule.Rule, from label.Label, spec ResolveSpec) []string {
	var kept []string
	for _, dep := range dependedLabels(r, spec.Attr, from) {
		if g.unnamed[inRepo(dep)] || slices.Contains(spec.UnnamedKinds, g.kinds[dep]) || !spec.DerivesNativeDeps && slices.Contains(nativeKinds, g.kinds[dep]) {
			kept = append(kept, dep.Rel(from.Repo, from.Pkg).String())
		}
	}
	slices.Sort(kept)
	return kept
}

var nativeKinds = []string{"cc_library", "cc_shared_library", "cc_import"}

func (g *buildGraph) noticeUnderivedDeps(c *config.Config, r *rule.Rule, from label.Label, spec ResolveSpec, kept []string) {
	have := make(map[label.Label]bool)
	for _, dep := range canonicalLabels(from, kept) {
		have[dep] = true
	}
	resolved := make(map[string]bool)
	for dep := range have {
		resolved[dep.Repo] = true
	}
	hub := func(repo string) bool {
		for _, parser := range externalParsers {
			if parser.DefaultRepo != "" && (repo == parser.DefaultRepo || strings.HasPrefix(repo, parser.DefaultRepo+"_")) {
				return true
			}
		}
		return resolved[repo]
	}
	underived := func(dep label.Label) bool {
		switch {
		case dep.Relative:
			return false
		case dep.Repo != "":
			return !hub(dep.Repo) && (spec.Derives == nil || !spec.Derives(dep))
		case slices.Contains(nativeKinds, g.kinds[dep]):
			return !spec.DerivesNativeDeps
		}
		return g.kinds[dep] == "" && !g.packages[dep.Pkg] && HasBuildFile(c, dep.Pkg)
	}
	var marked []string
	if old := As[*rule.Rule](r.PrivateAttr(writtenKey)); old != nil {
		marked = old.AttrStrings(spec.Attr)
	}
	for _, dep := range canonicalLabels(from, marked) {
		have[dep] = true
	}
	var lost []string
	for dep, written := range dependedIn(r, spec.Attr) {
		if !have[dep] && underived(dep) {
			lost = append(lost, written)
		}
	}
	slices.Sort(lost)
	if len(lost) == 0 {
		return
	}
	buildFile := fileBuildPath(&rule.File{Pkg: from.Pkg})
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s loses %s from %s: no source imports it and dx cannot tell where it came from; a \"# keep\" comment on the line keeps it",
		r.Kind(), r.Name(), buildFile, strings.Join(lost, ", "), spec.Attr,
	)})
}

type importedDeps struct {
	deps   []string
	locked []string
	placed bool
}

func ImportedDeps(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, refs []ImportRef, from label.Label, spec ResolveSpec) map[label.Label]bool {
	found := make(map[label.Label]bool)
	for _, dep := range lookupImports(c, ix, r, refs, from, spec).deps {
		found[CanonicalLabel(from, dep)] = true
	}
	return found
}

func lookupImports(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, refs []ImportRef, from label.Label, spec ResolveSpec) importedDeps {
	deps := make(map[string]bool)
	add := func(dep label.Label) {
		if dep == from || (spec.SkipDep != nil && spec.SkipDep(dep)) {
			return
		}
		if dep.Repo == "" && !dep.Relative {
			dep.Repo = from.Repo
		}
		deps[dep.Rel(from.Repo, from.Pkg).String()] = true
	}
	optional := func(ref ImportRef) bool {
		return ref.Optional || spec.Derived[ref.Root] || (spec.Optional != nil && spec.Optional(ref.Root))
	}
	placed := true
	var locked []string
	var ambiguous []ambiguousImport
	var failures []failedImport
	failed := make(map[string]bool)
	graph := buildGraphOf(c)
	writtenGroup := func(dep label.Label) label.Label {
		if dep == from {
			return dep
		}
		depended, target := dependedLabels(r, spec.Attr, from), CanonicalLabel(from, dep.String())
		if slices.Contains(depended, target) {
			return dep
		}
		if reexport, written := graph.writtenReexport(depended, []label.Label{target}); written {
			return reexport
		}
		if spec.Groups == nil {
			return dep
		}
		for _, group := range spec.Groups(ix, dep) {
			if slices.Contains(depended, CanonicalLabel(from, group.String())) {
				return group
			}
		}
		return dep
	}
	place := func(ref ImportRef, groups ...[]resolve.FindResult) {
		for _, matches := range groups {
			if len(matches) == 1 {
				add(writtenGroup(matches[0].Label))
			} else {
				ambiguous = append(ambiguous, ambiguousImport{ref: ref, matches: matches})
			}
		}
	}
	addExternal := func(dep label.Label) {
		if dep != from {
			dep := dep.Rel(from.Repo, from.Pkg).String()
			deps[dep] = true
			locked = append(locked, dep)
		}
	}
	keepWritten := func(provides func(dep label.Label) bool) bool {
		found := false
		for _, dep := range dependedLabels(r, spec.Attr, from) {
			if provides(dep) {
				add(dep)
				found = true
			}
		}
		return found
	}
	addProviders := func(ref ImportRef) bool {
		if spec.Providers == nil || ref.Relative {
			return false
		}
		found := false
		for _, dep := range spec.Providers(ref.Root) {
			if slices.Contains(spec.Referenced, dep.Pkg) || slices.Contains(dependedLabels(r, spec.Attr, from), dep) {
				addExternal(dep)
				found = true
			}
		}
		return found
	}
	keepOfStdLib := func(name string) {
		if spec.Provided != nil && spec.Provided(name) {
			return
		}
		var locked []label.Label
		if spec.External != nil {
			locked, _ = spec.External(name)
		}
		keepWritten(func(dep label.Label) bool {
			return slices.Contains(locked, dep) || spec.StdLibKind != nil && spec.StdLibKind(name, graph.kinds[dep])
		})
	}
	foreign := func(dep label.Label) bool { return slices.Contains(spec.ForeignKinds, graph.kinds[dep]) }
	keepForeign := func(name string) bool {
		return keepWritten(func(dep label.Label) bool { return foreign(dep) && graph.builtFrom(dep, name) })
	}
	for _, ref := range refs {
		name := ref.Root
		provided := addProviders(ref)
		outside, relative := true, false
		if origins := spec.Origins[name]; len(origins) > 0 && !mappedByOverride(c, spec.LanguageName, nil, name) {
			outside = false
			for _, origin := range origins {
				if own, done := lookupEnclosing(c, ix, spec, ref, origin.Packages, from, add); done || own.found() {
					place(ref, own.groups()...)
					continue
				}
				outside, relative = true, relative || !origin.Rooted
			}
		}
		if !outside {
			continue
		}
		var matches []resolve.FindResult
		var peers [][]resolve.FindResult
		var with []label.Label
		found, asset := "", ref.Relative && ref.Ext != ""
		aliased := ""
		if spec.Find != nil {
			lk := spec.Find(c, ix, ref)
			if lk.HasOverride {
				if spec.MarkUsed(name) {
					placed = false
					spec.FailConflict(from, name)
					continue
				}
				add(lk.Override)
				for _, dep := range lk.With {
					add(dep)
				}
				continue
			}
			if !ref.Relative && spec.IsStdLib != nil && spec.IsStdLib(name) {
				keepOfStdLib(name)
				continue
			}
			matches, with, found, asset, aliased = lk.Matches, lk.With, lk.Hint, asset || lk.Asset, lk.Package
		} else {
			own, done := lookupOwn(c, ix, spec, ref, from, add)
			if done {
				if !ref.Relative && spec.IsStdLib != nil && spec.IsStdLib(name) && !mappedByOverride(c, spec.LanguageName, nil, name) {
					keepOfStdLib(name)
				}
				continue
			}
			matches, peers = own.first, own.peers
			if !slices.Contains(matchedLabels(matches), from) && keepForeign(name) {
				continue
			}
		}
		if len(matches) == 0 && asset && ref.Ext != ".json" {
			placed = false
			spec.MarkUsed(name)
			continue
		}
		if len(matches) > 0 {
			for _, dep := range with {
				add(dep)
			}
			place(ref, matches)
			place(ref, peers...)
			continue
		}
		if spec.MarkUsed(name) {
			placed = false
			failed[name] = true
			continue
		}
		if known, knownOK := spec.WellKnown[name]; knownOK && !ref.Relative {
			if lbl, err := label.Parse(known); err == nil {
				replaces := func(dep label.Label) bool { return (dep.Repo != "" || foreign(dep)) && replacesLibrary(dep, lbl) }
				if !keepWritten(replaces) && !slices.ContainsFunc(canonicalLabels(from, spec.Implicit), replaces) {
					add(lbl)
				}
				continue
			}
		}
		if len(peers) > 0 && strings.HasSuffix(name, ".*") {
			place(ref, peers...)
			continue
		}
		hint := ""
		if spec.External != nil && !ref.Relative {
			var ext []label.Label
			ext, hint = spec.External(cmp.Or(aliased, name))
			// Why: a written dep of another repository that has the name of the import provides it; next to a lock only when it is not a package of a hub, which can be a left-over of an old lock.
			hub := func(dep label.Label) bool { return dep.Pkg != "" }
			if keepWritten(func(dep label.Label) bool {
				return dep.Repo != "" && dep.Name == name && (len(ext) == 0 || !hub(dep) && !slices.ContainsFunc(ext, func(l label.Label) bool { return !hub(l) }))
			}) {
				continue
			}
			switch {
			case len(ext) == 1 || len(ext) > 1 && spec.Conjoined != nil && spec.Conjoined(cmp.Or(aliased, name)):
				if aliased != "" {
					for _, dep := range with {
						add(dep)
					}
				}
				if spec.SharedNames {
					indexed := func(imp string) []resolve.FindResult {
						return ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: spec.LanguageName, Imp: imp}, spec.LanguageName)
					}
					if own := projectReplacing(indexed, ext[0], name); len(own) > 0 {
						place(ref, own)
						continue
					}
				}
				for _, lib := range ext {
					for _, dep := range writtenMajor(lib, dependedLabels(r, spec.Attr, from)) {
						addExternal(dep)
					}
				}
				continue
			case len(ext) > 1 && provided:
				continue
			case len(ext) > 1:
				placed = false
				if spec.Derived[name] {
					continue
				}
				failures = append(failures, failedImport{name: name, providers: formatLabels(ext)})
				continue
			}
		}
		if len(peers) > 0 {
			place(ref, peers...)
			continue
		}
		if relative && spec.DefaultImport != nil {
			if full := spec.DefaultImport(name); full != "" {
				own, done := lookupOwn(c, ix, spec, ImportRef{Spec: full, Root: full}, from, add)
				if done || own.found() {
					place(ref, own.groups()...)
					continue
				}
				if spec.External != nil {
					if ext, _ := spec.External(full); len(ext) == 1 {
						addExternal(ext[0])
						continue
					}
				}
			}
		}
		hint = cmp.Or(found, hint)
		if hint == "" && !ref.Relative && spec.MissingExternalHint != nil {
			hint = spec.MissingExternalHint(from.Pkg, cmp.Or(aliased, name))
		}
		placed = false
		if optional(ref) {
			continue
		}
		failures = append(failures, failedImport{name: name, module: ref.Spec, hint: hint, unread: !ref.Relative})
	}
	for _, scope := range spec.Unqualified {
		for _, name := range scope.Names {
			if matches := lookupUnqualified(c, ix, spec, scope.Packages, name, from); len(matches) > 0 {
				place(ImportRef{Spec: name, Root: name, Optional: true}, matches)
			}
		}
	}
	settled := maps.Clone(As[map[string]label.Label](r.PrivateAttr(settledKey)))
	if settled == nil {
		settled = make(map[string]label.Label)
	}
	if spec.SourceSets != nil {
		imported, depended := canonicalLabels(from, slices.Collect(maps.Keys(deps))), dependedLabels(r, spec.Attr, from)
		ambiguous = slices.DeleteFunc(ambiguous, func(imp ambiguousImport) bool {
			chosen := spec.SourceSets(from, matchedLabels(imp.matches), imported, depended)
			for _, dep := range chosen {
				add(dep)
			}
			if len(chosen) == 1 {
				settled[imp.ref.Root] = chosen[0]
			}
			return len(chosen) > 0
		})
	}
	needed := func(dep label.Label) bool {
		if dep.Repo == "" {
			dep.Repo = from.Repo
		}
		return deps[dep.Rel(from.Repo, from.Pkg).String()]
	}
	var providers []label.Label
	for _, imp := range ambiguous {
		chosen, found := settleAmbiguous(r, spec, from, imp.matches, needed)
		if !found && len(chosen) == 0 {
			var targets []label.Label
			for _, m := range imp.matches {
				targets = append(targets, CanonicalLabel(from, m.Label.String()))
			}
			if dep, written := graph.writtenReexport(dependedLabels(r, spec.Attr, from), targets); written {
				chosen, found = []label.Label{dep}, true
			}
		}
		if !found && len(chosen) == 0 {
			var external bool
			chosen, external = preferred(c, ix, spec, from, imp)
			found = len(chosen) == 1
			if external {
				locked = append(locked, chosen[0].Rel(from.Repo, from.Pkg).String())
			}
		}
		if !found {
			placed = false
			if spec.OneProvider || !optional(imp.ref) {
				failures = append(failures, failedImport{name: imp.ref.Root, providers: FormatMatches(imp.matches)})
			}
			continue
		}
		if len(chosen) == 1 {
			settled[imp.ref.Root] = chosen[0]
		}
		providers = append(providers, chosen...)
	}
	if kept := spec.unreadDeps(r, from, foreign, needed); len(kept) > 0 {
		for _, dep := range kept {
			deps[dep] = true
		}
		failures = slices.DeleteFunc(failures, func(failure failedImport) bool { return failure.unread })
	}
	for _, failure := range failures {
		failed[failure.name] = true
	}
	for _, failure := range failures {
		switch {
		case explained(c, ix, spec, failure.name, failed):
		case failure.providers != "":
			spec.FailAmbiguous(from, failure.name, failure.providers)
		default:
			spec.FailUnresolved(from, failure.name, failure.module, failure.hint)
		}
	}
	r.SetPrivateAttr(settledKey, settled)
	for _, target := range providers {
		add(target)
	}
	for _, dep := range spec.Implicit {
		deps[dep] = true
	}
	for _, dep := range append(writtenPackages(spec, dependedLabels(r, spec.Attr, from), from.Repo), qualifiedProviders(c, ix, spec, refs)...) {
		addExternal(dep)
	}
	return importedDeps{deps: UnionLabels(from, slices.Sorted(maps.Keys(deps))), locked: locked, placed: placed}
}

// Why: no lock says which files a dep of another repository or of another build system provides, so a written one that no import accounts for stays and is taken for the import that is missing.
func (spec ResolveSpec) unreadDeps(r *rule.Rule, from label.Label, foreign, needed func(label.Label) bool) []string {
	if len(spec.ForeignKinds) == 0 {
		return nil
	}
	written := maps.Clone(dependedIn(r, spec.Attr))
	maps.DeleteFunc(written, func(dep label.Label, _ string) bool { return needed(dep) || dep.Repo == "" && !foreign(dep) })
	return slices.Collect(maps.Values(written))
}

// Why: one build may link a library only once, and a name such as gtest_main, fmt_header_only or zlib_static is that library in another form.
func replacesLibrary(dep, library label.Label) bool {
	rest, ok := strings.CutPrefix(dep.Name, library.Name)
	return ok && (rest == "" || strings.ContainsAny(rest[:1], "_-"))
}

func DependsOn(r *rule.Rule, attr string, matches func(label.Label) bool) bool {
	for dep := range dependedIn(r, attr) {
		if matches(dep) {
			return true
		}
	}
	return false
}

func dependedLabels(r *rule.Rule, attr string, from label.Label) []label.Label {
	labels := slices.Collect(maps.Keys(dependedIn(r, attr)))
	return append(labels, canonicalLabels(from, r.AttrStrings(attr))...)
}

func canonicalLabels(from label.Label, deps []string) []label.Label {
	labels := make([]label.Label, 0, len(deps))
	for _, dep := range deps {
		labels = append(labels, CanonicalLabel(from, dep))
	}
	return labels
}

func settleAmbiguous(r *rule.Rule, spec ResolveSpec, from label.Label, matches []resolve.FindResult, needed func(label.Label) bool) ([]label.Label, bool) {
	depended := dependedIn(r, spec.Attr)
	var generated, written []label.Label
	for _, m := range matches {
		if m.Label == from {
			return []label.Label{from}, true
		}
		target := CanonicalLabel(from, m.Label.String())
		switch {
		case slices.Contains(generated, m.Label) || slices.Contains(written, m.Label):
		case slices.ContainsFunc(r.AttrStrings(spec.Attr), func(dep string) bool { return CanonicalLabel(from, dep) == target }):
			generated = append(generated, m.Label)
		case depended[target] != "":
			written = append(written, m.Label)
		}
	}
	if spec.SharedNames {
		chosen := slices.Concat(generated, written)
		return chosen, len(chosen) > 0
	}
	if len(generated) > 0 {
		return generated, true
	}
	if len(written) > 1 {
		written = slices.DeleteFunc(written, needed)
		return written, len(written) <= 1
	}
	return written, len(written) == 1
}

func preferred(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, from label.Label, imp ambiguousImport) (chosen []label.Label, external bool) {
	if spec.OwnPackageFirst {
		for _, m := range imp.matches {
			if m.Label.Pkg == from.Pkg && !slices.Contains(chosen, m.Label) {
				chosen = append(chosen, m.Label)
			}
		}
		if len(chosen) == 1 {
			return chosen, false
		}
	}
	names := []string{imp.ref.Root}
	if spec.Find == nil && spec.Lookups != nil {
		names = spec.Lookups(from.Pkg, imp.ref.Root)
	}
	for _, name := range names {
		own := resolve.ImportSpec{Lang: spec.LanguageName, Imp: closestBinding + name}
		if matches := ix.FindRulesByImportWithConfig(c, own, spec.LanguageName); len(matches) == 1 {
			return matchedLabels(matches), false
		}
	}
	if spec.NearestLocked != nil && !imp.ref.Relative {
		if locked := spec.NearestLocked(imp.ref.Root); len(locked) == 1 {
			return locked, true
		}
	}
	if spec.PrefersProject {
		return preferredByProject(spec, from, imp)
	}
	return nil, false
}

func preferredByProject(spec ResolveSpec, from label.Label, imp ambiguousImport) (chosen []label.Label, external bool) {
	dirs := append([]string{from.Pkg}, spec.ProjectDirs...)
	for _, m := range imp.matches {
		within := slices.ContainsFunc(dirs, func(dir string) bool {
			return dir == "" || m.Label.Pkg == dir || strings.HasPrefix(m.Label.Pkg, dir+"/")
		})
		if within && !slices.Contains(chosen, m.Label) {
			chosen = append(chosen, m.Label)
		}
	}
	if len(chosen) > 0 || spec.External == nil {
		return chosen, false
	}
	declared, _ := spec.External(imp.ref.Root)
	return declared, len(declared) == 1
}

func ChosenProvider(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label, lang, name string) (label.Label, bool) {
	imp := resolve.ImportSpec{Lang: lang, Imp: name}
	if override, found := FindRuleWithOverride(c, imp, lang); found {
		return override.Abs(from.Repo, from.Pkg), true
	}
	if matches := ix.FindRulesByImportWithConfig(c, imp, lang); len(matches) == 1 {
		return matches[0].Label, true
	}
	settled, found := As[map[string]label.Label](r.PrivateAttr(settledKey))[name]
	return settled, found
}

func lookupOwn(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, ref ImportRef, from label.Label, add func(label.Label)) (ownMatches, bool) {
	name := ref.Root
	imp := resolve.ImportSpec{Lang: spec.LanguageName, Imp: name}
	override, mapped := FindRuleWithOverride(c, imp, spec.LanguageName)
	if !mapped && !ref.Relative && spec.IsStdLib != nil && spec.IsStdLib(name) {
		return ownMatches{}, true
	}
	if mapped {
		if spec.MarkUsed(name) {
			spec.FailConflict(from, name)
			return ownMatches{}, true
		}
		add(override)
		return ownMatches{}, true
	}
	keys := []string{name}
	if spec.Lookups != nil {
		keys = spec.Lookups(from.Pkg, name)
	}
	indexed := func(lang, imp string) []resolve.FindResult {
		return ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: lang, Imp: imp}, lang)
	}
	inPeers := func(imp string) (groups [][]resolve.FindResult) {
		for _, lang := range spec.Peers {
			if results := indexed(lang, imp); len(results) > 0 {
				groups = append(groups, results)
			}
		}
		return groups
	}
	if spec.Candidates != nil {
		keys = slices.Concat(keys, spec.Candidates(name))
	}
	for _, key := range keys {
		if key != name {
			if mapping, mappingFound := FindRuleWithOverride(c, resolve.ImportSpec{Lang: spec.LanguageName, Imp: key}, spec.LanguageName); mappingFound {
				add(mapping)
				return ownMatches{}, true
			}
		}
		if key != name && spec.LockedPrefixes && lockedDeeper(spec.External, name, key) && len(indexed(spec.LanguageName, key)) > 0 {
			return ownMatches{}, false
		}
		own := slices.Clone(indexed(spec.LanguageName, key))
		for _, lang := range spec.ProvidedBy {
			own = append(own, ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: spec.LanguageName, Imp: key}, lang)...)
		}
		wholePackage := name == key+".*" && !isJVMClass(key)
		if len(own) > 0 && !wholePackage {
			return ownMatches{first: own}, false
		}
		peers := inPeers(key)
		if len(peers) > 0 && isJVMClass(key) {
			own, peers = peers[0], nil
		}
		if len(own) > 0 || len(peers) > 0 {
			return ownMatches{first: own, peers: peers}, false
		}
	}
	return ownMatches{}, false
}

func lockedDeeper(external func(name string) ([]label.Label, string), name, key string) bool {
	if external == nil {
		return false
	}
	locked, _ := external(name)
	above, _ := external(key)
	return len(locked) > 0 && !slices.Equal(locked, above)
}

func lookupEnclosing(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, ref ImportRef, packages []string, from label.Label, add func(label.Label)) (ownMatches, bool) {
	candidates := spec.Candidates
	for _, pkg := range packages {
		if candidates != nil {
			spec.Candidates = func(name string) []string {
				return slices.DeleteFunc(candidates(name), func(key string) bool { return !strings.HasPrefix(key, pkg+".") })
			}
		}
		full := pkg + "." + ref.Root
		if own, done := lookupOwn(c, ix, spec, ImportRef{Spec: full, Root: full}, from, add); done || own.found() {
			return own, done
		}
	}
	return ownMatches{}, false
}

func lookupUnqualified(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, packages []string, name string, from label.Label) []resolve.FindResult {
	for _, pkg := range packages {
		full := pkg + "." + name
		if mapped, found := FindRuleWithOverride(c, resolve.ImportSpec{Lang: spec.LanguageName, Imp: full}, spec.LanguageName); found {
			return []resolve.FindResult{{Label: mapped.Abs(from.Repo, from.Pkg)}}
		}
		for _, lang := range append([]string{spec.LanguageName}, spec.Peers...) {
			matches := visibleFrom(from, ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: lang, Imp: full}, lang))
			if len(matches) == 0 {
				continue
			}
			if slices.Contains(matchedLabels(matches), from) || spec.MarkUsed(full) {
				return nil
			}
			return matches
		}
	}
	return nil
}

func visibleFrom(from label.Label, matches []resolve.FindResult) []resolve.FindResult {
	if !inMainSourceSet(from.Pkg) {
		return matches
	}
	return slices.DeleteFunc(slices.Clone(matches), func(m resolve.FindResult) bool { return inTestSourceSet(m.Label.Pkg) })
}

func unwrapRefs(raw any, spec ResolveSpec) ([]ImportRef, bool) {
	if spec.UnwrapRefs != nil {
		if refs, ok := spec.UnwrapRefs(raw); ok {
			return refs, true
		}
	}
	if spec.Unwrap == nil {
		return nil, false
	}
	names, ok := spec.Unwrap(raw)
	if !ok {
		return nil, false
	}
	refs := make([]ImportRef, 0, len(names))
	for _, name := range names {
		refs = append(refs, ImportRef{Spec: name, Root: name})
	}
	return refs, true
}

func formatLabels(labels []label.Label) string {
	out := make([]string, 0, len(labels))
	for _, l := range labels {
		out = append(out, l.String())
	}
	sort.Strings(out)
	return fmt.Sprintf("[%s]", strings.Join(out, ", "))
}
