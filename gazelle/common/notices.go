package common

import (
	"cmp"
	"fmt"
	"path"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type noticeQueue[T comparable] struct {
	mu    sync.Mutex
	items []T
}

func (q *noticeQueue[T]) add(item T) {
	q.mu.Lock()
	defer q.mu.Unlock()
	q.items = append(q.items, item)
}

func (q *noticeQueue[T]) take(compare func(a, b T) int) []T {
	q.mu.Lock()
	defer q.mu.Unlock()
	out := slices.SortedFunc(slices.Values(q.items), compare)
	q.items = nil
	return append([]T{}, slices.Compact(out)...)
}

type BuildNotice struct {
	Path    string `json:"path"`
	Message string `json:"message"`
	Fix     Fix    `json:"fix,omitzero"`

	Unresolved *UnresolvedImport `json:"unresolved,omitempty"`

	once string
}

type UnresolvedImport struct {
	Language string   `json:"language"`
	Package  string   `json:"package"`
	Import   string   `json:"import"`
	Modules  []string `json:"modules,omitempty"`
}

func compareBuildNotices(a, b BuildNotice) int {
	return cmp.Or(cmp.Compare(a.Path, b.Path), cmp.Compare(a.Message, b.Message))
}

var missingMains, lostDeps, depNotices, skippedSources noticeQueue[BuildNotice]

func TakeMissingMains() []BuildNotice { return missingMains.take(compareBuildNotices) }

func TakeLostDeps() []BuildNotice { return lostDeps.take(compareBuildNotices) }

var unplacedImports = &ErrorSink{}

func TakeDepNotices() []BuildNotice {
	notices := depNotices.take(compareBuildNotices)
	for _, e := range unplacedImports.Take() {
		notice := BuildNotice{Path: e.Fix.File, Message: e.Message, Fix: e.Fix}
		if e.Kind == KindUnresolvedImport {
			notice.Unresolved = &UnresolvedImport{Language: e.Language, Package: e.Package.Rel, Import: e.Import, Modules: e.Modules}
		}
		notices = append(notices, notice)
	}
	slices.SortFunc(notices, compareBuildNotices)
	return notices
}

func NoticeAcceptedDeprecations(lock, version string) {
	depNotices.add(BuildNotice{Path: lock, Message: lock + " locks TypeScript 5, so tsc accepts the options TypeScript 6 deprecates (ignore_deprecations = \"" + version + "\")"})
}

func TakeSkippedFiles() []BuildNotice {
	seen := make(map[string]bool)
	return slices.DeleteFunc(skippedSources.take(compareBuildNotices), func(notice BuildNotice) bool {
		repeated := seen[notice.once]
		seen[notice.once] = notice.once != ""
		return repeated
	})
}

func NoticeSkippedFile(file, cause string) {
	skippedSources.add(BuildNotice{Path: file, Message: file + " " + cause})
}

func NoticeSkippedFileOnce(once, file, cause string) {
	skippedSources.add(BuildNotice{Path: file, Message: file + " " + cause, once: once})
}

func NoticeUnplacedImports(entries []GenerationError) bool {
	if slices.ContainsFunc(entries, func(e GenerationError) bool { return !e.IsUnplacedImport() }) {
		return false
	}
	for _, e := range entries {
		unplacedImports.Add(e)
	}
	return true
}

func NoticeMissingDep(file *rule.File, r *rule.Rule, dep, cause string) {
	buildFile := fileBuildPath(file)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf("%s %q in %s needs %s in deps: %s", r.Kind(), r.Name(), buildFile, dep, cause)})
}

func isProgram(kinds map[string]rule.KindInfo, r *rule.Rule) bool {
	_, registered := kinds[r.Kind()]
	return registered && strings.HasSuffix(r.Kind(), "_binary")
}

func NoticeMissingMains(args language.GenerateArgs) {
	if args.File == nil {
		return
	}
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	entries := NewEntries(args, kinds)
	rules := MergedRules(args)
	outputs := packageOutputs(args, rules)
	for _, r := range rules {
		if !isProgram(kinds, r) {
			continue
		}
		files := entries.goneMains(r, func(name string) bool { return outputs[name] })
		if len(files) == 0 {
			continue
		}
		for i, name := range files {
			files[i] = path.Join(args.Rel, name)
		}
		missing := "main file " + files[0] + " does not exist"
		if len(files) > 1 {
			missing = "main files " + strings.Join(files, ", ") + " do not exist"
		}
		NoticeBroken(args.File, r, missing)
	}
	noticeUnsureSources(args, entries, rules, outputs)
}

func noticeUnsureSources(args language.GenerateArgs, entries *Entries, rules []*rule.Rule, outputs map[string]bool) {
	unknown := unknownWriter(args, entries.kinds)
	for _, r := range rules {
		if _, owned := entries.kinds[r.Kind()]; !owned || HeldName(r) || r.ShouldKeep() || HasComputedSources(r) {
			continue
		}
		var files []string
		for _, src := range ruleSources(args.File, r) {
			name, local := LocalSource(args.Rel, src)
			if local && !outputs[name] && entries.classify(src) == MissingEntry && unknown(name) {
				files = append(files, path.Join(args.Rel, name))
			}
		}
		if len(files) == 0 {
			continue
		}
		slices.Sort(files)
		NoticeUnsureSources(args.File, r, slices.Compact(files))
	}
}

func NoticeUnsureSources(file *rule.File, r *rule.Rule, files []string) {
	missing := files[0] + " does not exist, and dx cannot tell whether a macro writes it"
	if len(files) > 1 {
		missing = strings.Join(files, ", ") + " do not exist, and dx cannot tell whether a macro writes them"
	}
	noticeMain(file, r, "stays: "+missing+`; delete the target if none does, or add "# keep" above it`)
}

func NoticeExcludedOnly(args language.GenerateArgs) {
	if args.File == nil {
		return
	}
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	entries := NewEntries(args, kinds)
	removed := RemovedRules(args)
	for _, r := range args.File.Rules {
		if !slices.Contains(removed, r) && ExistingRule(&rule.File{Rules: args.OtherGen}, r.Kind(), r.Name()) == nil && entries.onlyExcludedSources(r) {
			NoticeStays(args.File, r, "`# gazelle:exclude` leaves out all of its sources")
		}
	}
}

func (e *Entries) onlyExcludedSources(r *rule.Rule) bool {
	if _, owned := e.kinds[r.Kind()]; !owned || HeldName(r) || r.ShouldKeep() || HasComputedSources(r) {
		return false
	}
	files := ruleSources(e.args.File, r)
	return len(files) > 0 && AllMatch(files, func(src string) bool { return excludedSource(e.args, src) }) && e.Unedited(r)
}

func NoticeBroken(file *rule.File, r *rule.Rule, reason string) {
	noticeMain(file, r, "is broken: "+reason+"; fix or delete the target")
}

func NoticeStays(file *rule.File, r *rule.Rule, reason string) {
	noticeMain(file, r, "stays: "+reason+"; delete the target if nothing needs it")
}

func noticeMain(file *rule.File, r *rule.Rule, text string) {
	buildFile := fileBuildPath(file)
	missingMains.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf("%s %q in %s %s", r.Kind(), r.Name(), buildFile, text)})
}

const programLibraryKey = "dx_program_library"

func MarkProgramLibrary(r *rule.Rule) { r.SetPrivateAttr(programLibraryKey, true) }

type deletedProgram struct {
	kind, name, attr string
	deps             []string
}

func DeletedPrograms(args language.GenerateArgs) (noticeLostDeps func()) {
	if args.File == nil {
		return func() {}
	}
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	entries := NewEntries(args, kinds)
	removed := RemovedRules(args)
	var deleted []deletedProgram
	for _, r := range removed {
		if !isProgram(kinds, r) {
			continue
		}
		files, attr := programFiles(args.File, r), depsAttr(kinds[r.Kind()])
		deps := slices.DeleteFunc(ExprSources(args.File, r.Attr(attr)), func(dep string) bool {
			name, local := entries.localName(dep)
			own := entries.index().rules[name]
			return slices.Contains(files, dep) || local && own != nil && (slices.Contains(removed, own) || slices.ContainsFunc(ruleSources(args.File, own), func(src string) bool {
				return slices.ContainsFunc(append(compiledNames(src), src), func(name string) bool { return slices.Contains(files, name) })
			}))
		})
		if len(deps) > 0 {
			deleted = append(deleted, deletedProgram{r.Kind(), r.Name(), attr, deps})
		}
	}
	if len(deleted) == 0 {
		return func() {}
	}
	var written []string
	for _, r := range args.OtherGen {
		if _, adopted := adoptionOf(r); !adopted && (isProgram(kinds, r) || r.PrivateAttr(programLibraryKey) != nil) {
			written = append(written, r.Name())
		}
	}
	return func() {
		defer OriginalKinds(args, kinds)()
		rules := slices.DeleteFunc(slices.Clone(args.File.Rules), func(r *rule.Rule) bool { return slices.Contains(removed, r) })
		carried := entries.reachedDeps(rules, written)
		buildFile := fileBuildPath(args.File)
		for _, program := range deleted {
			lost := slices.DeleteFunc(program.deps, func(dep string) bool { return carried[CanonicalLabel(entries.from(), dep)] })
			if len(lost) == 0 {
				continue
			}
			lostDeps.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
				"%s %q is deleted from %s, and no program generated there has its %s %s; add them to the new target if it needs them",
				program.kind, program.name, buildFile, program.attr, strings.Join(lost, ", "),
			)})
		}
	}
}

func (e *Entries) reachedDeps(rules []*rule.Rule, open []string) map[label.Label]bool {
	reached := make(map[label.Label]bool)
	for _, name := range open {
		reached[label.New("", e.args.Rel, name)] = true
	}
	for len(open) > 0 {
		name := open[0]
		open = open[1:]
		i := slices.IndexFunc(rules, func(r *rule.Rule) bool { return r.Name() == name })
		if i < 0 {
			continue
		}
		for _, value := range ExprSources(e.args.File, rules[i].Attr(depsAttr(e.kinds[rules[i].Kind()]))) {
			dep := CanonicalLabel(e.from(), value)
			if reached[dep] {
				continue
			}
			reached[dep] = true
			if local, ok := e.localName(value); ok {
				open = append(open, local)
			}
		}
	}
	return reached
}
