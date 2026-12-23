package fsharp

import (
	"fmt"
	"maps"
	"regexp"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var hiddenRe = regexp.MustCompile(`(?m)^(?:\[<.*?>\]\s*)?(?:type|and|exception|module)\s+(?:\[<.*?>\]\s*)?(?:internal|private)\s+(?:rec\s+)?(?:\w+\.)*(\w+)`)

func (f sourceFacts) hidden() []string {
	var names []string
	for _, m := range hiddenRe.FindAllSubmatch(common.MaskFSharpStyle(f.content), -1) {
		names = append(names, string(m[1]))
	}
	return names
}

func (f sourceFacts) names(pkg string) []string {
	names := ParseReferencedNames(f.content, pkg)
	for _, path := range f.localOpens() {
		names = append(names, localOpenKeys(path, pkg)...)
	}
	return names
}

func checkSplit(main string, sources map[string]common.ParsedSource) error {
	own := sources[main].Facts.(sourceFacts)
	declared := ParseDeclaredNames(own.content)
	for _, src := range slices.Sorted(maps.Keys(sources)) {
		if sources[src].Main {
			continue
		}
		used := own.names(sources[src].Package)
		for _, name := range sources[src].Facts.(sourceFacts).hidden() {
			if slices.Contains(used, name) && !slices.Contains(declared, name) {
				return fmt.Errorf("%s defines main and gets its own %s, which cannot use the internal %s of %s; make %s public, or list the files in a %s you write", main, BinaryKind, name, src, name, BinaryKind)
			}
		}
	}
	return nil
}
