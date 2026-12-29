package common

import (
	"io/fs"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func WalkSources(c *config.Config, languageName string, fail FailFunc, visit func(rel string) error) error {
	ignored := BazelIgnored(c, languageName, fail)
	return WalkDir(c, "", func(rel string, d fs.DirEntry, err error) error {
		switch {
		case d == nil:
			return err
		case d.IsDir() && (d.Name() == "node_modules" || d.Name() == ".git" || ignored.Has(rel)):
			return fs.SkipDir
		case rel != "" && (Excluded(c, rel) || GitIgnored(c, rel, d.IsDir(), languageName, fail)):
			if d.IsDir() {
				return fs.SkipDir
			}
			return nil
		case err != nil:
			NoteSkipped(languageName, rel, err)
			return fs.SkipDir
		case !d.Type().IsRegular():
			return nil
		}
		return visit(rel)
	})
}

const kotlinSourcesKind = "kotlin-sources"

func HasKotlinSources(c *config.Config, languageName string, fail FailFunc) (bool, error) {
	type result struct {
		found bool
		err   error
	}
	r := Cached(c, kotlinSourcesKind, "", func() result {
		found := false
		err := WalkSources(c, languageName, fail, func(rel string) error {
			if !HasExt(rel, []string{".kt"}) {
				return nil
			}
			found = true
			return fs.SkipAll
		})
		return result{found, err}
	})
	return r.found, r.err
}
