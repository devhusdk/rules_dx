package common

import (
	"fmt"
	"path"
	"slices"
	"sort"
	"strings"
	"unicode"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
)

func Normalize(base string) (string, error) {
	var b strings.Builder
	b.Grow(len(base))
	pending := false
	for _, c := range base {
		if c == '_' || unicode.IsLetter(c) || unicode.IsDigit(c) {
			if pending && b.Len() > 0 {
				b.WriteByte('_')
			}
			pending = false
			b.WriteRune(c)
			continue
		}
		pending = true
	}
	out := b.String()
	if strings.Trim(out, "_") == "" {
		return "", fmt.Errorf("naming: %q normalizes to an empty target name", base)
	}
	return out, nil
}

func stripExt(base string, exts []string) (string, bool) {
	for _, ext := range exts {
		if before, ok := strings.CutSuffix(base, ext); ok {
			return before, true
		}
	}
	return "", false
}

func DirTargetName(dir string) (string, error) {
	return Normalize(path.Base(dir))
}

func RootTargetName(hints ...string) string {
	for _, hint := range hints {
		if name, err := Normalize(hint); err == nil {
			return name
		}
	}
	return "lib"
}

func PackageTargetName(args language.GenerateArgs, hints ...string) (string, error) {
	if args.Rel != "" {
		return DirTargetName(args.Rel)
	}
	repoName := ""
	if args.Config != nil {
		repoName = args.Config.RepoName
	}
	return RootTargetName(append(append([]string{}, hints...), repoName)...), nil
}

func PackageLibraryName(args language.GenerateArgs, lang string, kinds map[string]rule.KindInfo) (string, error) {
	name, err := PackageTargetName(args)
	if err != nil {
		return "", err
	}
	return name + librarySuffix(args, name, lang, kinds), nil
}

func librarySuffix(args language.GenerateArgs, name, lang string, kinds map[string]rule.KindInfo) string {
	foreign := func(r *rule.Rule) bool {
		return r.Name() == name && strings.HasSuffix(r.Kind(), "_library") && !owns(kinds, r.Kind())
	}
	if slices.ContainsFunc(args.OtherGen, foreign) ||
		args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return foreign(r) && HasSourceOnDisk(args, r) }) {
		return "_" + lang
	}
	return ""
}

func owns(kinds map[string]rule.KindInfo, kind string) bool {
	_, ok := kinds[kind]
	return ok
}

func Stem(name string, exts []string) string {
	base := path.Base(name)
	if trimmed, ok := stripExt(base, exts); ok {
		return trimmed
	}
	return base
}

func IsEntryFile(name string, exts []string) bool {
	base := path.Base(name)
	for _, ext := range exts {
		if base == "main"+ext {
			return true
		}
	}
	return false
}

func BinaryName(target string) string {
	return target + "_bin"
}

func UnitTestName(target string) string {
	return target + "_test"
}

func SnakeName(name string, exts []string) (string, error) {
	stem := Stem(name, exts)
	var b strings.Builder
	b.Grow(len(stem) + 4)
	isUpper := func(c byte) bool { return c >= 'A' && c <= 'Z' }
	isLowerOrDigit := func(c byte) bool { return (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') }
	for i := 0; i < len(stem); i++ {
		c := stem[i]
		if isUpper(c) && i > 0 {
			prev := stem[i-1]
			nextLower := i+1 < len(stem) && stem[i+1] >= 'a' && stem[i+1] <= 'z'
			if isLowerOrDigit(prev) || (isUpper(prev) && nextLower) {
				b.WriteByte('_')
			}
		}
		if isUpper(c) {
			c += 'a' - 'A'
		}
		b.WriteByte(c)
	}
	return Normalize(b.String())
}

func ClassIdentity(name string, exts []string) string {
	short := Stem(name, exts)
	if _, class, ok := strings.CutLast(short, "."); ok {
		return class
	}
	return short
}

func IsTestSource(name string, exts []string, suffixes []string) bool {
	short := Stem(name, exts)
	for _, suffix := range suffixes {
		if strings.HasSuffix(short, suffix) {
			return true
		}
	}
	return false
}

func SuffixTestName(name string, exts, suffixes []string) (string, error) {
	stem := Stem(name, exts)
	for _, suffix := range suffixes {
		if before, ok := strings.CutSuffix(stem, suffix); ok {
			stem = before
			break
		}
	}
	return Normalize(stem + "_test")
}

type Claimant struct {
	Name    string
	Source  string
	Kind    string
	Kinds   []string
	Yield   func()
	Holder  *rule.Rule
	Blocked string
	Test    *rule.Rule
	Sole    bool
}

type CollisionError struct {
	Name      string
	Claimants []string
}

func (e *CollisionError) Error() string {
	return fmt.Sprintf("naming: normalized name %q claimed by %s; rename a source or keep one target handwritten",
		e.Name, strings.Join(e.Claimants, ", "))
}

func UnionStrings(a, b []string) []string {
	seen := make(map[string]bool, len(a)+len(b))
	var out []string
	for _, s := range append(append([]string{}, a...), b...) {
		if !seen[s] {
			seen[s] = true
			out = append(out, s)
		}
	}
	sort.Strings(out)
	return out
}

const FixtureTestonlyDirective = "dx_fixture_testonly"

func SetFixtureTestonly(c *config.Config, on bool) {
	if c.Exts == nil {
		c.Exts = map[string]any{}
	}
	c.Exts[FixtureTestonlyDirective] = on
}

func FixtureTestonly(c *config.Config, rel string) bool {
	if c == nil {
		return false
	}
	on := As[bool](c.Exts[FixtureTestonlyDirective])
	return on && IsFixturePath(rel)
}

func IsFixturePath(rel string) bool {
	padded := "/" + rel + "/"
	return strings.Contains(padded, "/tests/") || strings.Contains(padded, "/fixtures/") || strings.Contains(padded, "/testdata/")
}

func MarkFixtureTestonly(args language.GenerateArgs, rules ...*rule.Rule) {
	if !FixtureTestonly(args.Config, args.Rel) || packageDefaultTestonly(args.File) {
		return
	}
	for _, r := range rules {
		if ExistingRule(args.File, r.Kind(), r.Name()) == nil {
			r.SetAttr("testonly", true)
		}
	}
}

func InheritTestonly(file *rule.File, info rule.KindInfo, lib, dependent *rule.Rule) {
	if file != nil {
		if old, err := merger.Match(file.Rules, lib, info, nil); err == nil && old != nil && old.Attr("testonly") != nil {
			lib = old
		}
	}
	if lib.AttrBool("testonly") {
		dependent.SetAttr("testonly", true)
	}
}

func packageDefaultTestonly(file *rule.File) bool {
	if file == nil {
		return false
	}
	for _, r := range file.Rules {
		if r.Kind() == "package" {
			return r.AttrBool("default_testonly")
		}
	}
	return false
}

func CarryAttr(file *rule.File, gen *rule.Rule, attr string) {
	if existing := ExistingRule(file, gen.Kind(), gen.Name()); existing != nil {
		if expr := existing.Attr(attr); expr != nil {
			gen.SetAttr(attr, expr)
		}
	}
}

func ExistingRule(file *rule.File, kind, name string) *rule.Rule {
	if file == nil {
		return nil
	}
	for _, e := range file.Rules {
		if e.Kind() == kind && e.Name() == name {
			return e
		}
	}
	return nil
}
