package common

import (
	"fmt"
	"slices"
	"sort"
	"strings"
	"sync"
)

type PackageRef struct {
	Rel   string
	Known bool
}

var UnknownPackage = PackageRef{}

func InPackage(rel string) PackageRef { return PackageRef{Rel: rel, Known: true} }

type GenerationError struct {
	Language   string
	Package    PackageRef
	Generating PackageRef
	Message    string
	Kind       string
	Import     string
	Modules    []string
	Fix        Fix
}

func FailedIn(entries []GenerationError, generating PackageRef) bool {
	return slices.ContainsFunc(entries, func(e GenerationError) bool {
		return !generating.Known || !e.Package.Known || e.Package == generating || e.Generating == generating
	})
}

const (
	KindUnresolvedImport = "unresolved_import"
	KindAmbiguousImport  = "ambiguous_import"
)

func (e GenerationError) IsUnplacedImport() bool {
	return e.Kind == KindUnresolvedImport || e.Kind == KindAmbiguousImport
}

type Fix struct {
	File      string `json:"file"`
	Directive string `json:"directive"`
}

type ErrorSink struct {
	mu      sync.Mutex
	entries []GenerationError
}

var Errors = &ErrorSink{}

func (s *ErrorSink) Add(entries ...GenerationError) {
	if len(entries) == 0 {
		return
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.entries = append(s.entries, entries...)
}

func (s *ErrorSink) failFor(language string) FailFunc {
	return func(pkg PackageRef, format string, args ...any) {
		s.Add(GenerationError{Language: language, Package: pkg, Message: fmt.Sprintf(format, args...)})
	}
}

func (s *ErrorSink) Reset() {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.entries = nil
}

func (s *ErrorSink) Drain() []GenerationError {
	s.mu.Lock()
	defer s.mu.Unlock()
	entries := s.entries
	s.entries = nil
	return entries
}

func (s *ErrorSink) Take() []GenerationError { return SortErrors(s.Drain()) }

func SortErrors(entries []GenerationError) []GenerationError {
	sort.Slice(entries, func(i, j int) bool {
		a, b := entries[i], entries[j]
		if a.Language != b.Language {
			return a.Language < b.Language
		}
		if a.Package.Known != b.Package.Known {
			return !a.Package.Known
		}
		if a.Package.Rel != b.Package.Rel {
			return a.Package.Rel < b.Package.Rel
		}
		return a.Message < b.Message
	})
	type failure struct {
		pkg     PackageRef
		message string
		kind    string
		name    string
		fix     Fix
	}
	out := entries[:0]
	seen := map[failure]int{}
	for _, e := range entries {
		key := failure{pkg: e.Package, message: e.Message, kind: e.Kind, name: e.Import, fix: e.Fix}
		at, found := seen[key]
		if !found {
			seen[key] = len(out)
			out = append(out, e)
			continue
		}
		out[at].Modules = slices.Compact(slices.Sorted(slices.Values(slices.Concat(out[at].Modules, e.Modules))))
	}
	if len(out) == 0 {
		return nil
	}
	return out
}

func Report(entries []GenerationError) []string {
	msgs := make([]string, 0, len(entries))
	for _, e := range entries {
		label := "//" + e.Package.Rel + ":"
		if !e.Package.Known || strings.Contains(e.Message, label) {
			msgs = append(msgs, e.Message)
			continue
		}
		msgs = append(msgs, label+" "+e.Message)
	}
	return msgs
}

func Messages(entries []GenerationError) []string {
	msgs := make([]string, 0, len(entries))
	for _, e := range entries {
		msgs = append(msgs, e.Message)
	}
	return msgs
}
