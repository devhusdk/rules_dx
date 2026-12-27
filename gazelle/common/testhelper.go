package common

import (
	"path/filepath"

	"github.com/bazelbuild/bazel-gazelle/language"
)

type testHelpers struct {
	parse func(content []byte) ParsedSource
	names map[string]bool
	read  map[string]ParsedSource
}

func (h *testHelpers) start(args language.GenerateArgs, isTest func(name string) bool) {
	h.names = make(map[string]bool)
	clear(h.read)
	for _, name := range args.RegularFiles {
		if !isTest(name) {
			continue
		}
		content, err := ReadSource(filepath.Join(args.Dir, name))
		if err != nil {
			continue
		}
		src := h.parse(content)
		h.read[string(content)] = src
		h.names[name] = src.TestHelper
	}
}

func (h *testHelpers) in(name string) bool { return h.names[name] }

func (h *testHelpers) take(content []byte) ParsedSource {
	src, ok := h.read[string(content)]
	if !ok {
		return h.parse(content)
	}
	delete(h.read, string(content))
	return src
}

func (h *testHelpers) is(path string) (bool, error) {
	content, err := ReadOptional(path)
	if content == nil {
		return false, err
	}
	return h.parse(content).TestHelper, nil
}
