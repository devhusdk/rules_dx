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
)

type Reporter interface {
	Fail(pkg PackageRef, format string, args ...any)
	Failed() bool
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
	if args.File == nil || args.Config == nil {
		return func() {}
	}
	original := make(map[string]string)
	for _, kind := range slices.Backward(slices.Sorted(maps.Keys(kinds))) {
		original[mappedKind(args.Config.KindMap, kind)] = kind
	}
	written := args.File.Rules
	args.File.Rules = slices.Clone(written)
	for i, r := range written {
		wrapped, aliased := args.Config.AliasMap[r.Kind()]
		if !aliased {
			wrapped = r.Kind()
		}
		if kind, ok := original[wrapped]; ok && kind != r.Kind() {
			unmapped := *r
			unmapped.SetKind(kind)
			args.File.Rules[i] = &unmapped
		}
	}
	return func() { args.File.Rules = written }
}

func mappedKind(kindMap map[string]config.MappedKind, kind string) string {
	for seen := make(map[string]bool); !seen[kind]; {
		seen[kind] = true
		if mapped, ok := kindMap[kind]; ok {
			kind = mapped.KindName
		}
	}
	return kind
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

var (
	nameTakenMu      sync.Mutex
	nameTakenNotices []NameTakenNotice
)

func TakeNamesTaken() []NameTakenNotice {
	nameTakenMu.Lock()
	out := nameTakenNotices
	nameTakenNotices = nil
	nameTakenMu.Unlock()
	if out == nil {
		out = []NameTakenNotice{}
	}
	slices.SortFunc(out, func(a, b NameTakenNotice) int {
		return cmp.Or(cmp.Compare(a.Path, b.Path), cmp.Compare(a.Language, b.Language), cmp.Compare(a.Message, b.Message))
	})
	return slices.Compact(out)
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
			if holder := nameHolder(args, c, planned); holder != "" {
				nameTakenMu.Lock()
				nameTakenNotices = append(nameTakenNotices, NameTakenNotice{Path: c.Source, Language: languageName, Message: c.lost() + ": " + holder})
				nameTakenMu.Unlock()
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

func OwnMain(args language.GenerateArgs, kinds map[string]rule.KindInfo, r *rule.Rule, src string, isEntry func(name string) bool) (holder *rule.Rule, covered bool) {
	if !HasOwnMain(args, kinds, r, isEntry) {
		return nil, false
	}
	srcs := LocalSources(args.File, r, "main")
	if len(srcs) == 0 {
		srcs = LocalSources(args.File, r, "srcs")
	}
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
	stale := staleOwned(args, kinds, owns)
	return WithoutRules(args, func(r *rule.Rule) bool { return stale(r, false) && !survivesEmpty(r, kinds[r.Kind()]) })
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

func CustomRunnerTests(file *rule.File, other []*rule.Rule, kind, defaultRunner string) map[string]bool {
	names := make(map[string]bool)
	check := func(r *rule.Rule) {
		if runner := r.AttrString("runner"); r.Kind() == kind && runner != "" && runner != defaultRunner {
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
		return (owns == nil || owns(r)) && (renewed || !entries.outlivesSources(r))
	}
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
	return slices.ContainsFunc(ruleSources(args.File, r), func(src string) bool {
		name, local := LocalSource(args.Rel, src)
		return local && Excluded(args.Config, path.Join(args.Rel, name))
	})
}

func GeneratedBinary(r *rule.Rule, attr string) bool {
	target, ok := strings.CutSuffix(r.Name(), BinaryName(""))
	main := path.Base(r.AttrString("main"))
	return ok && target != "" && slices.ContainsFunc(r.AttrStrings(attr), func(library string) bool {
		return library == ":"+target || library == ":"+strings.TrimSuffix(main, path.Ext(main))
	})
}

func CoveredBinary(file *rule.File, kind, want string, covers func(*rule.Rule) bool) bool {
	if file == nil {
		return false
	}
	return slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == kind && r.Name() != want && covers(r)
	})
}

func ExportedFiles(file *rule.File) map[string]bool {
	files := make(map[string]bool)
	if file == nil {
		return files
	}
	for _, r := range file.Rules {
		if r.Kind() != "exports_files" || len(r.Args()) == 0 {
			continue
		}
		list, ok := r.Args()[0].(*build.ListExpr)
		if !ok {
			continue
		}
		for _, item := range list.List {
			if s, sOK := item.(*build.StringExpr); sOK {
				files[s.Value] = true
			}
		}
	}
	return files
}

func FormatMatches(matches []resolve.FindResult) string {
	labels := make([]string, 0, len(matches))
	for _, match := range matches {
		labels = append(labels, match.Label.String())
	}
	sort.Strings(labels)
	return fmt.Sprintf("[%s]", strings.Join(labels, ", "))
}

type SingleFileSpec struct {
	LanguageName string
	LibraryKind  string
	IsSource     func(name string) bool
	OwnsByName   bool
	TargetName   func(name string) (string, error)
	ParseImports func(content []byte, dir string) []ImportRef
	IsStdLib     func(name string) bool
	Candidates   func(name string) []string
	Wrap         func(imports []ImportRef) any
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
	var sources []string
	for _, name := range args.RegularFiles {
		if spec.IsSource(name) {
			sources = append(sources, name)
		}
	}
	sort.Strings(sources)
	if len(sources) == 0 {
		return MergeStaleOwned(args, language.GenerateResult{}, kinds, singleFileOwns(args, spec, nil))
	}
	type plan struct {
		name    string
		src     string
		imports []ImportRef
	}
	var plans []plan
	for _, src := range sources {
		content, err := ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", spec.LanguageName, args.Rel, src, err)
			continue
		}
		name, err := spec.TargetName(src)
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
			continue
		}
		p := plan{name: name, src: src}
		seen := make(map[refKey]bool)
		for _, ref := range spec.ParseImports(content, path.Dir(path.Join(args.Rel, src))) {
			key := refKey{ref.Root, ref.ModuleExt}
			if seen[key] || (!ref.Relative && skipStdLib(args, spec.LanguageName, spec.IsStdLib, spec.Candidates, ref.Root)) {
				continue
			}
			seen[key] = true
			p.imports = append(p.imports, ref)
		}
		SortRefs(p.imports)
		plans = append(plans, p)
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	claimants := make([]Claimant, 0, len(plans))
	for _, p := range plans {
		claimants = append(claimants, Claimant{Name: p.name, Source: p.src, Kind: spec.LibraryKind})
	}
	if err := CheckClaims(args.File, args.OtherGen, claimants); err != nil {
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
	return MergeStaleOwned(args, result, kinds, singleFileOwns(args, spec, generated))
}

func singleFileOwns(args language.GenerateArgs, spec SingleFileSpec, generated map[string]bool) func(*rule.Rule) bool {
	if !spec.OwnsByName {
		return nil
	}
	return func(r *rule.Rule) bool { return generated[r.Name()] || !HasSourceOnDisk(args, r) }
}

var utf8BOM = []byte{0xEF, 0xBB, 0xBF}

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

func ReadOptional(path string) ([]byte, error) {
	content, err := ReadSource(path)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	return content, err
}

type FailFunc = func(pkg PackageRef, format string, args ...any)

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
	return "cannot read the manifest: " + e.Err.Error() + " (" + e.Path + ")"
}

func (e *ManifestError) Unwrap() error { return e.Err }

func FailManifest(rep Reporter, languageName string, err error) {
	pkg := UnknownPackage
	if manifest := (*ManifestError)(nil); errors.As(err, &manifest) {
		dir, _ := path.Split(manifest.Path)
		pkg = InPackage(strings.TrimSuffix(dir, "/"))
	}
	rep.Fail(pkg, "%s: %v", languageName, err)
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
		content, err := ReadSource(filepath.Join(args.Dir, filepath.FromSlash(file)))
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
	PackageErr error
	Main       bool
	MainClass  string
	Launchable []string
	Imports    []string
	Facts      any
	API        SourceAPI
}

type SingleDirSpec struct {
	Android      bool
	OwnsByName   bool
	LanguageName string
	LibraryKind  string
	IsSource     func(name string) bool
	IsHeader     func(name string) bool
	IsMainFile   func(name string) bool
	IsEntryFile  func(name string) bool
	DirName      func(dir string) (string, error)
	NameSuffix   string
	RootHint     func(args language.GenerateArgs) string
	Parse        func(content []byte) ParsedSource
	DefinesMain  func(content []byte) bool
	MainRule     string
	ParseImports func(content []byte) []string
	IsStdLib     func(name string) bool
	Candidates   func(name string) []string
	OrderSrcs    func(name string, sources []string, contents map[string][]byte, parsed map[string]ParsedSource) ([]string, error)
	MakeRule     func(name string, sources []string, headers []string) *rule.Rule
	Extend       func(r *rule.Rule, files []string, contents map[string][]byte) error
	Wrap         func(imports []string) any
	Tests        *TestSpec
	Binaries     *BinarySpec
	Parsed       map[string]ParsedSource
	Friends      bool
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
	parsed := spec.parseSource(content, spec.IsMainFile == nil || spec.IsMainFile(name))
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
	var sources []string
	var headers []string
	var tests []string
	for _, name := range args.RegularFiles {
		switch {
		case spec.Tests != nil && spec.Tests.IsSource(name):
			tests = append(tests, name)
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
	binaries := make(generatedBinaries)
	if spec.Binaries != nil {
		binaries = spec.generatedBinaries(args, kinds)
	}
	if len(sources) > 0 || len(headers) > 0 || len(binaries) > 0 {
		claimed := handwrittenSources(args.File, kinds, spec.binaryKind, func(kind, name string) bool {
			if spec.binaryKind(kind) {
				return binaries.named(name)
			}
			return !spec.OwnsByName || name == libName()
		})
		for src := range handwrittenTestSources(args.File, spec.Tests) {
			claimed[src] = true
		}
		maps.DeleteFunc(binaries, func(src string, _ ExistingBinary) bool { return claimed[src] })
		sources = slices.DeleteFunc(sources, func(name string) bool { return claimed[name] })
		headers = slices.DeleteFunc(headers, func(name string) bool { return claimed[name] })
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
		var owns func(*rule.Rule) bool
		if spec.OwnsByName {
			owns = OwnsByName(args, "")
		}
		if testOwns != nil {
			byName := owns
			owns = func(r *rule.Rule) bool {
				return testOwns(r) && (byName == nil || byName(r))
			}
		}
		return MergeStaleOwned(args, language.GenerateResult{}, kinds, withoutNestedSources(args, spec.ownsBinaries(args, kinds, dirLibrary{}, binaries, owns)))
	}
	hasLib := len(sources) > 0 || len(headers) > 0
	var lib dirLibrary
	if hasLib {
		var ok bool
		lib, ok = generateDirLibrary(args, spec, sources, headers, binaries, rep)
		if !ok {
			return language.GenerateResult{}
		}
		hasLib = !lib.empty
	}
	owned := make(map[string]bool)
	var named []*rule.Rule
	if spec.Tests != nil {
		owned = testOwners(args.File, args.OtherGen, spec.Tests, tests)
		for _, src := range tests {
			if name, err := spec.Tests.Name(src); err == nil && !owned[src] {
				named = append(named, rule.NewRule(spec.Tests.Kind, name))
			}
		}
	}
	entries := NewEntries(args, kinds)
	var owns func(*rule.Rule) bool
	if spec.OwnsByName {
		libName := ""
		if hasLib {
			libName = lib.name
		}
		owns = OwnsByName(args, libName)
	}
	if testOwns != nil {
		byName := owns
		owns = func(r *rule.Rule) bool {
			return testOwns(r) && (byName == nil || byName(r))
		}
	}
	if lib.empty {
		inner := owns
		owns = func(r *rule.Rule) bool {
			return entries.brokenLibrary(r, spec.LibraryKind, lib.name) || inner == nil || inner(r)
		}
	}
	owns = withoutNestedSources(args, spec.ownsBinaries(args, kinds, lib, binaries, owns))
	remaining := WithoutStale(args, kinds, func(r *rule.Rule) bool {
		return !binaries.named(r.Name()) && (owns == nil || owns(r))
	})
	var plans []plannedRule
	for _, main := range lib.mains {
		var r, holder *rule.Rule
		var err error
		var names []string
		if spec.Binaries.MainClass {
			r, holder = spec.makeClassBinary(args, remaining, entries, lib, main, named)
		} else {
			r, holder, err = spec.makeBinary(args, remaining, lib, main, binaries, named)
			names = spec.unresolvedImports(args, main.parsed.Imports, nil)
		}
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %s: %v", spec.LanguageName, args.Rel, main.src, err)
			continue
		}
		if r == nil {
			continue
		}
		named = append(named, r)
		imports := spec.Wrap(names)
		if set, ok := imports.(ImportSet); ok {
			set.Optional = binaries[main.src].optionalImports(ruleLabel(args, lib.name), spec.Binaries.Implicit)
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
			content, err := ReadSource(filepath.Join(args.Dir, src))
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
			plans = append(plans, plannedRule{
				name:    testName,
				src:     src,
				rule:    r,
				kinds:   append([]string{spec.Tests.Kind}, spec.Tests.AltKinds...),
				imports: spec.Wrap(spec.unresolvedImports(args, parsed.Imports, spec.Tests.IsImplicit)),
			})
		}
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	var claimants []Claimant
	if hasLib {
		claimants = append(claimants, Claimant{Name: lib.name, Source: args.Rel, Kind: lib.kind, Kinds: []string{spec.LibraryKind}})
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
		result.Gen = append(result.Gen, lib.rule)
		result.Imports = append(result.Imports, spec.Wrap(lib.imports))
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
	if owns != nil {
		claimed := make(map[string]string, len(claimants))
		for _, c := range claimants {
			claimed[c.Name] = c.Kind
		}
		inner := owns
		owns = func(r *rule.Rule) bool {
			if kind, ok := claimed[r.Name()]; ok && kind != r.Kind() {
				return true
			}
			return inner(r)
		}
	}
	result = MergeStaleOwned(args, result, kinds, owns)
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
	if file == nil || !spec.OwnsByName || spec.Tests == nil {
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
		if spec.Tests.generatedTest(r) {
			left[r.Name()] = true
		}
	}
	return left
}

func withoutNestedSources(args language.GenerateArgs, owns func(*rule.Rule) bool) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		for _, src := range ruleSources(args.File, r) {
			name, local := LocalSource(args.Rel, src)
			if local && strings.Contains(name, "/") && sourceOnDisk(args.Dir, name) {
				return false
			}
		}
		return owns == nil || owns(r)
	}
}

type dirLibrary struct {
	name    string
	kind    string
	rule    *rule.Rule
	imports []string
	mains   []mainSource
	empty   bool

	launchable map[string]bool
}

func handwrittenSources(file *rule.File, kinds map[string]rule.KindInfo, binary func(kind string) bool, regenerated func(kind, name string) bool) map[string]bool {
	named := make(map[string]bool)
	if file == nil || file.File == nil {
		return named
	}
	build.Walk(file.File, func(x build.Expr, _ []build.Expr) {
		call, ok := x.(*build.CallExpr)
		if !ok {
			return
		}
		attrs := []string{"srcs", "hdrs", "moc_hdrs", "main"}
		if fn, fnOK := call.X.(*build.Ident); fnOK {
			if _, owned := kinds[fn.Name]; owned {
				if regenerated(fn.Name, ruleName(call)) {
					return
				}
				if !binary(fn.Name) {
					attrs = []string{"srcs", "hdrs", "moc_hdrs"}
				}
			} else if fn.Name == "filegroup" {
				return
			}
		}
		for _, arg := range call.List {
			assign, assignOK := arg.(*build.AssignExpr)
			if !assignOK {
				continue
			}
			key, assignOK := assign.LHS.(*build.Ident)
			if !assignOK || !slices.Contains(attrs, key.Name) {
				continue
			}
			for _, src := range ExprSources(file, assign.RHS) {
				if name, local := LocalSource(file.Pkg, src); local {
					named[name] = true
				}
			}
		}
	})
	return named
}

func ruleName(call *build.CallExpr) string {
	for _, arg := range call.List {
		assign, ok := arg.(*build.AssignExpr)
		if !ok {
			continue
		}
		if key, keyOK := assign.LHS.(*build.Ident); keyOK && key.Name == "name" {
			if s, sOK := assign.RHS.(*build.StringExpr); sOK {
				return s.Value
			}
		}
	}
	return ""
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

func mainOwners(file *rule.File, kind string) map[string]bool {
	owned := exportedFiles(file)
	if file == nil || kind == "" {
		return owned
	}
	for _, r := range file.Rules {
		if r.Kind() != kind {
			continue
		}
		for _, src := range LocalSources(file, r, "srcs") {
			owned[src] = true
		}
		if main := r.AttrString("main"); main != "" {
			owned[strings.TrimPrefix(main, ":")] = true
		}
	}
	return owned
}

func ExistingLibraryName(file *rule.File, kind string, sources []string) (string, bool) {
	if file == nil {
		return "", false
	}
	have := make(map[string]bool, len(sources))
	for _, src := range sources {
		have[src] = true
	}
	for _, r := range file.Rules {
		if r.Kind() != kind {
			continue
		}
		named := false
		for _, src := range ExprSources(file, r.Attr("srcs")) {
			name, _ := LocalSource(file.Pkg, src)
			if have[path.Clean(name)] {
				named = true
			} else if name == src {
				named = false
				break
			}
		}
		if named {
			return r.Name(), true
		}
	}
	return "", false
}

func dirLibraryName(args language.GenerateArgs, spec SingleDirSpec) (string, error) {
	if args.Rel != "" {
		name, err := spec.DirName(args.Rel)
		return name + spec.NameSuffix, err
	}
	var hints []string
	if spec.RootHint != nil {
		hints = append(hints, spec.RootHint(args))
	}
	name, err := PackageTargetName(args, hints...)
	return name + spec.NameSuffix, err
}

func generateDirLibrary(args language.GenerateArgs, spec SingleDirSpec, sources, headers []string, binaries generatedBinaries, rep Reporter) (dirLibrary, bool) {
	name, err := dirLibraryName(args, spec)
	if err != nil {
		rep.Fail(InPackage(args.Rel), "%s: %s: %v", spec.LanguageName, args.Rel, err)
		return dirLibrary{}, false
	}
	var mains []mainSource
	owned := mainOwners(args.File, spec.MainRule)
	skipped := make(map[string]bool)
	packages := make(map[string]bool)
	seen := make(map[string]bool)
	launchable := make(map[string]bool)
	contents := make(map[string][]byte, len(sources))
	parsedSources := make(map[string]ParsedSource, len(sources))
	var raw []string
	for _, file := range append(append([]string{}, sources...), headers...) {
		content, readErr := ReadSource(filepath.Join(args.Dir, file))
		if readErr != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", spec.LanguageName, args.Rel, file, readErr)
			continue
		}
		parsed := spec.parseFile(file, content)
		if parsed.Main {
			if owned[file] && binaries[file].Rule == nil {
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
			packages[parsed.Package] = true
			if spec.Parsed != nil {
				spec.Parsed[filepath.Join(args.Dir, file)] = parsed
			}
		}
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
	if len(packages) > 1 {
		names := slices.Sorted(maps.Keys(packages))
		rep.Fail(InPackage(args.Rel), "%s: %s: mixed packages %s in one directory; split the directory before adopting generation", spec.LanguageName, args.Rel, strings.Join(names, ", "))
		return dirLibrary{}, false
	}
	fromSDK := func(root string, isSDK func(string) bool) bool {
		return spec.Android && isSDK(root) && !mappedByOverride(args.Config, spec.LanguageName, spec.Candidates, root)
	}
	android := slices.ContainsFunc(raw, func(root string) bool { return fromSDK(root, IsAndroidSDKPlatform) })
	var imports []string
	for _, root := range raw {
		if android && fromSDK(root, IsAndroidPlatformImport) {
			continue
		}
		if skipStdLib(args, spec.LanguageName, spec.IsStdLib, spec.Candidates, root) {
			continue
		}
		imports = append(imports, root)
	}
	sort.Strings(imports)
	if len(skipped) > 0 {
		kept := make([]string, 0, len(sources))
		for _, src := range sources {
			if !skipped[src] {
				kept = append(kept, src)
			}
		}
		sources = kept
	}
	if len(sources) == 0 && len(headers) == 0 {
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
	return dirLibrary{name: name, kind: lib.Kind(), rule: lib, imports: imports, mains: mains, launchable: launchable}, true
}

type ResolveSpec struct {
	LanguageName        string
	WantKind            string
	Attr                string
	Unwrap              func(raw any) ([]string, bool)
	UnwrapRefs          func(raw any) ([]ImportRef, bool)
	Fallback            []string
	Implicit            []string
	Find                func(c *config.Config, ix *resolve.RuleIndex, ref ImportRef) JSLookup
	IsStdLib            func(name string) bool
	Candidates          func(name string) []string
	Lookups             func(pkg, name string) []string
	WellKnown           map[string]string
	MarkUsed            func(name string) bool
	SkipDep             func(dep label.Label) bool
	Optional            func(name string) bool
	Derived             map[string]bool
	SharedNames         bool
	External            func(name string) ([]label.Label, string)
	MissingExternalHint func(pkg, name string) string
	FailConflict        func(from label.Label, name string)
	FailUnresolved      func(from label.Label, name string, hint string)
	FailAmbiguous       func(from label.Label, name string, matches string)
}

type ambiguousImport struct {
	ref     ImportRef
	matches []resolve.FindResult
}

func ResolveSingle(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, raw any, from label.Label, spec ResolveSpec) {
	refs, ok := unwrapRefs(raw, spec)
	if !ok {
		return
	}
	if r.Kind() != spec.WantKind {
		return
	}
	defer KeepComputed(r, from)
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
	var ambiguous []ambiguousImport
	for _, ref := range refs {
		name := ref.Root
		var matches []resolve.FindResult
		if spec.Find != nil {
			lk := spec.Find(c, ix, ref)
			if lk.HasOverride {
				if spec.MarkUsed(name) {
					spec.FailConflict(from, name)
					continue
				}
				add(lk.Override)
				continue
			}
			if !ref.Relative && spec.IsStdLib != nil && spec.IsStdLib(name) {
				continue
			}
			matches = lk.Matches
		} else {
			var done bool
			matches, done = lookupOwn(c, ix, spec, ref, from, add)
			if done {
				continue
			}
		}
		if len(matches) == 0 && ref.Relative && len(spec.Fallback) > 0 {
			fb, mapped := findFallback(c, ix, spec.Fallback, name, from)
			if mapped {
				add(fb.Override)
				continue
			}
			matches = fb.Matches
			if len(matches) == 0 && fb.SelfMatch {
				continue
			}
		}
		if len(matches) == 0 && ref.Relative && ref.Ext != "" {
			spec.MarkUsed(name)
			continue
		}
		switch len(matches) {
		case 1:
			add(matches[0].Label)
		case 0:
			if spec.MarkUsed(name) {
				continue
			}
			if known, knownOK := spec.WellKnown[name]; knownOK && !ref.Relative {
				if lbl, err := label.Parse(known); err == nil {
					add(lbl)
					continue
				}
			}
			hint := ""
			if spec.External != nil && !ref.Relative {
				var ext []label.Label
				ext, hint = spec.External(name)
				switch {
				case len(ext) == 1:
					if ext[0] != from {
						deps[ext[0].Rel(from.Repo, from.Pkg).String()] = true
					}
					continue
				case len(ext) > 1:
					if spec.Derived[name] {
						continue
					}
					spec.FailAmbiguous(from, name, formatLabels(ext))
					continue
				}
			}
			if hint == "" && !ref.Relative && spec.MissingExternalHint != nil {
				hint = spec.MissingExternalHint(from.Pkg, name)
			}
			if optional(ref) {
				continue
			}
			spec.FailUnresolved(from, name, hint)
		default:
			ambiguous = append(ambiguous, ambiguousImport{ref: ref, matches: matches})
		}
	}
	needed := func(dep label.Label) bool { return deps[dep.Rel(from.Repo, from.Pkg).String()] }
	settled := maps.Clone(As[map[string]label.Label](r.PrivateAttr(settledKey)))
	if settled == nil {
		settled = make(map[string]label.Label)
	}
	var providers []label.Label
	for _, imp := range ambiguous {
		chosen, found := settleAmbiguous(r, spec, from, imp.matches, needed)
		if !found {
			if !optional(imp.ref) {
				spec.FailAmbiguous(from, imp.ref.Root, FormatMatches(imp.matches))
			}
			continue
		}
		if len(chosen) == 1 {
			settled[imp.ref.Root] = chosen[0]
		}
		providers = append(providers, chosen...)
	}
	r.SetPrivateAttr(settledKey, settled)
	for _, target := range providers {
		add(target)
	}
	for _, dep := range spec.Implicit {
		deps[dep] = true
	}
	if union := UnionLabels(from, r.AttrStrings(spec.Attr), slices.Sorted(maps.Keys(deps))); len(union) > 0 {
		r.SetAttr(spec.Attr, KeepSelects(from, union))
	}
}

func settleAmbiguous(r *rule.Rule, spec ResolveSpec, from label.Label, matches []resolve.FindResult, needed func(label.Label) bool) ([]label.Label, bool) {
	depended := As[map[string]map[label.Label]bool](r.PrivateAttr(dependedKey))[spec.Attr]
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
		case depended[target]:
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

func lookupOwn(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, ref ImportRef, from label.Label, add func(label.Label)) (matches []resolve.FindResult, done bool) {
	name := ref.Root
	imp := resolve.ImportSpec{Lang: spec.LanguageName, Imp: name}
	override, found := FindRuleWithOverride(c, imp, spec.LanguageName)
	if !found && !ref.Relative && spec.IsStdLib != nil && spec.IsStdLib(name) {
		return nil, true
	}
	if found {
		if spec.MarkUsed(name) {
			spec.FailConflict(from, name)
			return nil, true
		}
		add(override)
		return nil, true
	}
	ownIndex := !ref.Relative || !slices.Contains(JSModuleExts, ref.ModuleExt)
	keys := []string{name}
	if spec.Lookups != nil {
		keys = spec.Lookups(from.Pkg, name)
	}
	mappedKey := false
	for _, key := range keys {
		if !ownIndex {
			break
		}
		kimp := resolve.ImportSpec{Lang: spec.LanguageName, Imp: key}
		if key != name {
			if mapping, mappingFound := FindRuleWithOverride(c, kimp, spec.LanguageName); mappingFound {
				add(mapping)
				mappedKey = true
				break
			}
		}
		if matches = ix.FindRulesByImportWithConfig(c, kimp, spec.LanguageName); len(matches) > 0 {
			break
		}
	}
	if mappedKey {
		return nil, true
	}
	if len(matches) == 0 && ownIndex {
		var cands []string
		if spec.Candidates != nil {
			cands = spec.Candidates(name)
		}
		mapped := false
		for _, cand := range cands {
			cimp := resolve.ImportSpec{Lang: spec.LanguageName, Imp: cand}
			if mapping, mappingFound := FindRuleWithOverride(c, cimp, spec.LanguageName); mappingFound {
				add(mapping)
				mapped = true
				break
			}
			if matches = ix.FindRulesByImportWithConfig(c, cimp, spec.LanguageName); len(matches) > 0 {
				break
			}
		}
		if mapped {
			return nil, true
		}
	}
	return matches, false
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

type fallbackLookup struct {
	Override  label.Label
	Matches   []resolve.FindResult
	SelfMatch bool
}

func findFallback(c *config.Config, ix *resolve.RuleIndex, langs []string, name string, from label.Label) (fallbackLookup, bool) {
	var out fallbackLookup
	seen := make(map[label.Label]bool)
	for _, lang := range langs {
		found := FindJSImport(c, ix, lang, name, true)
		if found.HasOverride {
			return fallbackLookup{Override: found.Override}, true
		}
		for _, m := range found.Matches {
			if m.Label == from {
				out.SelfMatch = true
				continue
			}
			if !seen[m.Label] {
				seen[m.Label] = true
				out.Matches = append(out.Matches, m)
			}
		}
	}
	if len(out.Matches) > 0 {
		out.SelfMatch = false
	}
	return out, false
}

func formatLabels(labels []label.Label) string {
	out := make([]string, 0, len(labels))
	for _, l := range labels {
		out = append(out, l.String())
	}
	sort.Strings(out)
	return fmt.Sprintf("[%s]", strings.Join(out, ", "))
}
