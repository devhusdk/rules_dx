package common

import (
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TrackFileRefs(r *rule.Rule, attr string, sourceExts, files []string, file *rule.File, refs map[string][]string) error {
	byHand := fmt.Sprintf("write this %s by hand and add # gazelle:exclude", r.Kind())
	tracked := append(r.AttrStrings("srcs"), r.AttrString("main"))
	genOuts := GenruleOutputs(file)
	extra := make(map[string]bool)
	var listed []string
	computed := false
	if old := ExistingRule(file, r.Kind(), r.Name()); old != nil {
		listed = old.AttrStrings(attr)
		computed = listed == nil && old.Attr(attr) != nil
	}
	mayHide := computed || slices.ContainsFunc(listed, isLabelRef)
	for _, src := range slices.Sorted(maps.Keys(refs)) {
		for _, raw := range refs[src] {
			ref := path.Clean(raw)
			switch {
			case strings.ContainsAny(ref, "/\\"):
				return fmt.Errorf("%s reads %q outside this directory; move it here or %s", src, raw, byHand)
			case slices.Contains(tracked, ref):
			case genOuts[ref]:
				extra[ref] = true
			case !slices.Contains(files, ref):
				if mayHide {
					continue
				}
				return fmt.Errorf("%s reads %q, which is missing from this directory and is not a genrule output here", src, raw)
			case slices.Contains(sourceExts, filepath.Ext(ref)):
				return fmt.Errorf("%s imports %q, which generation leaves out of srcs; rename it or %s", src, raw, byHand)
			default:
				extra[ref] = true
			}
		}
	}
	for _, src := range listed {
		if !slices.Contains(tracked, src) && (slices.Contains(files, src) || genOuts[src] || isLabelRef(src)) {
			extra[src] = true
		}
	}
	if len(extra) > 0 {
		r.SetAttr(attr, slices.Sorted(maps.Keys(extra)))
	}
	return nil
}

func isLabelRef(src string) bool { return strings.Contains(src, ":") }
