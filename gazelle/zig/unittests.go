package zig

import (
	"iter"
	"maps"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const moduleAttr = "module"

type unitTests struct {
	args   language.GenerateArgs
	files  moduleFiles
	result language.GenerateResult
	rules  []*rule.Rule
}

func addUnitTests(args language.GenerateArgs, files moduleFiles, runners runners, result language.GenerateResult, rep common.Reporter) language.GenerateResult {
	u := unitTests{args: args, files: files, result: result}
	if args.File != nil {
		u.rules = args.File.Rules
	}
	wanted := make(map[string]bool)
	for target, main := range u.targets() {
		if !files[main].tests {
			continue
		}
		wanted[target] = true
		if name, ok := u.name(target, main); ok {
			test := rule.NewRule(TestKind, name)
			test.SetAttr(moduleAttr, ":"+target)
			files.setTestData(args, test, main, rep)
			runners.set(test, main)
			u.result.Gen = append(u.result.Gen, test)
			u.result.Imports = append(u.result.Imports, common.WrapImportSet(nil))
			u.result.Empty = slices.DeleteFunc(u.result.Empty, func(e *rule.Rule) bool { return e.Kind() == TestKind && e.Name() == name })
		}
	}
	entries := common.NewEntries(args, zigKinds)
	for _, r := range u.rules {
		target, tests := u.tested(r)
		if !tests || wanted[target] || u.generates(r.Name()) || !u.judged(target) {
			continue
		}
		switch {
		case isUnitTestName(r.Name(), target) && entries.Unedited(r):
			u.result.Empty = append(u.result.Empty, rule.NewRule(TestKind, r.Name()))
		case !r.ShouldKeep():
			common.NoticeStays(args.File, r, "no test block is left in the main file of "+target)
		}
	}
	return u.result
}

func (u *unitTests) targets() iter.Seq2[string, string] {
	mains := make(map[string]string)
	for _, r := range u.rules {
		if main := common.LocalSources(u.args.File, r, "main"); compiles(r) && len(main) == 1 && !u.removes(r.Name()) {
			mains[r.Name()] = main[0]
		}
	}
	for _, r := range u.result.Gen {
		if compiles(r) {
			mains[u.written(r)] = r.AttrString("main")
		}
	}
	for _, r := range u.rules {
		if compiles(r) && slices.Contains(r.AttrStrings("tags"), "manual") {
			delete(mains, r.Name())
		}
	}
	return func(yield func(string, string) bool) {
		for _, target := range slices.Sorted(maps.Keys(mains)) {
			if !yield(target, mains[target]) {
				return
			}
		}
	}
}

func compiles(r *rule.Rule) bool { return r.Kind() == LibraryKind || r.Kind() == BinaryKind }

func (u *unitTests) written(r *rule.Rule) string {
	if common.ExistingRule(u.args.File, r.Kind(), r.Name()) == nil {
		for _, old := range u.rules {
			if old.Kind() == r.Kind() && old.AttrString("main") == r.AttrString("main") {
				return old.Name()
			}
		}
	}
	return r.Name()
}

func (u *unitTests) tested(r *rule.Rule) (string, bool) {
	module := r.AttrString(moduleAttr)
	if r.Kind() != TestKind || module == "" {
		return "", false
	}
	return common.SiblingName(u.args.Config, u.args.Rel, module)
}

func (u *unitTests) name(target, main string) (string, bool) {
	for _, r := range u.rules {
		if of, tests := u.tested(r); tests && of == target && !u.generates(r.Name()) {
			return r.Name(), isUnitTestName(r.Name(), target)
		}
		if r.Kind() == TestKind && slices.Contains(common.LocalSources(u.args.File, r, "main"), main) {
			return "", false
		}
	}
	name := common.UnitTestName(target)
	for u.generates(name) || u.taken(name) {
		target += "_unit"
		name = common.UnitTestName(target)
	}
	return name, true
}

func (u *unitTests) generates(name string) bool {
	return slices.ContainsFunc(slices.Concat(u.result.Gen, u.args.OtherGen), func(r *rule.Rule) bool { return r.Name() == name })
}

func (u *unitTests) removes(name string) bool {
	return slices.ContainsFunc(u.result.Empty, func(r *rule.Rule) bool { return r.Name() == name })
}

func (u *unitTests) taken(name string) bool {
	return !u.removes(name) && slices.ContainsFunc(u.rules, func(r *rule.Rule) bool { return r.Name() == name })
}

func (u *unitTests) judged(target string) bool {
	if !u.taken(target) {
		return true
	}
	for name, main := range u.targets() {
		if _, read := u.files[main]; name == target {
			return read
		}
	}
	return false
}

func isUnitTestName(name, target string) bool {
	middle, ok := strings.CutPrefix(name, target)
	return ok && strings.ReplaceAll(middle, "_unit", "") == common.UnitTestName("")
}
