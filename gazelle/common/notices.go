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
}

func compareBuildNotices(a, b BuildNotice) int {
	return cmp.Or(cmp.Compare(a.Path, b.Path), cmp.Compare(a.Message, b.Message))
}

var missingMains, lostDeps noticeQueue[BuildNotice]

func TakeMissingMains() []BuildNotice { return missingMains.take(compareBuildNotices) }

func TakeLostDeps() []BuildNotice { return lostDeps.take(compareBuildNotices) }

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
		files := programFiles(args.File, r)
		gone := func(file string) bool {
			name, local := LocalSource(args.Rel, file)
			return local && entries.Gone(name) && !outputs[name]
		}
		if len(files) == 0 || !AllMatch(files, gone) {
			continue
		}
		for i, file := range files {
			name, _ := LocalSource(args.Rel, file)
			files[i] = path.Join(args.Rel, name)
		}
		missing := "main file " + files[0] + " does not exist"
		if len(files) > 1 {
			missing = "main files " + strings.Join(files, ", ") + " do not exist"
		}
		NoticeBroken(args.File, r, missing)
	}
}

func NoticeBroken(file *rule.File, r *rule.Rule, reason string) {
	buildFile := fileBuildPath(file)
	missingMains.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s is broken: %s; fix or delete the target",
		r.Kind(), r.Name(), buildFile, reason,
	)})
}

const programLibraryKey = "dx_program_library"

func MarkProgramLibrary(r *rule.Rule) { r.SetPrivateAttr(programLibraryKey, true) }

type deletedProgram struct {
	kind, name string
	deps       []string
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
		files := programFiles(args.File, r)
		deps := slices.DeleteFunc(ExprSources(args.File, r.Attr("deps")), func(dep string) bool {
			name, local := entries.localName(dep)
			own := entries.rules[name]
			return local && own != nil && (slices.Contains(removed, own) || slices.ContainsFunc(ruleSources(args.File, own), func(src string) bool { return slices.Contains(files, src) }))
		})
		if len(deps) > 0 {
			deleted = append(deleted, deletedProgram{r.Kind(), r.Name(), deps})
		}
	}
	if len(deleted) == 0 {
		return func() {}
	}
	var written []string
	for _, r := range args.OtherGen {
		if isProgram(kinds, r) || r.PrivateAttr(programLibraryKey) != nil {
			written = append(written, r.Name())
		}
	}
	return func() {
		rules := slices.DeleteFunc(slices.Clone(args.File.Rules), func(r *rule.Rule) bool { return slices.Contains(removed, r) })
		carried := entries.reachedDeps(rules, written)
		buildFile := fileBuildPath(args.File)
		for _, program := range deleted {
			lost := slices.DeleteFunc(program.deps, func(dep string) bool { return carried[CanonicalLabel(entries.from(), dep)] })
			if len(lost) == 0 {
				continue
			}
			lostDeps.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
				"%s %q is deleted from %s, and no program generated there has its deps %s; add them to the new target if it needs them",
				program.kind, program.name, buildFile, strings.Join(lost, ", "),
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
		for _, value := range ExprSources(e.args.File, rules[i].Attr("deps")) {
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
