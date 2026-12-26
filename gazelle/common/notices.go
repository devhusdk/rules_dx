package common

import (
	"cmp"
	"fmt"
	"path"
	"slices"
	"strings"
	"sync"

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

type MissingMainNotice struct {
	Path    string `json:"path"`
	Message string `json:"message"`
}

var missingMains noticeQueue[MissingMainNotice]

func TakeMissingMains() []MissingMainNotice {
	return missingMains.take(func(a, b MissingMainNotice) int {
		return cmp.Or(cmp.Compare(a.Path, b.Path), cmp.Compare(a.Message, b.Message))
	})
}

func NoticeMissingMains(args language.GenerateArgs) {
	if args.File == nil {
		return
	}
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	entries := NewEntries(args, kinds)
	buildFile := fileBuildPath(args.File)
	for _, r := range MergedRules(args) {
		if _, registered := kinds[r.Kind()]; !registered || !strings.HasSuffix(r.Kind(), "_binary") {
			continue
		}
		files := programFiles(args.File, r)
		gone := func(file string) bool {
			name, local := LocalSource(args.Rel, file)
			return local && entries.Gone(name)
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
		missingMains.add(MissingMainNotice{Path: buildFile, Message: fmt.Sprintf(
			"%s %q in %s is broken: %s; fix or delete the target",
			r.Kind(), r.Name(), buildFile, missing,
		)})
	}
}
