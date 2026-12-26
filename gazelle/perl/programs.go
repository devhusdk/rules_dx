package perl

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	scriptDirs      = []string{"bin", "script"}
	perlInterpreter = regexp.MustCompile(`^perl[0-9.]*$`)
	coveringKinds   = []string{BinaryKind, LibraryKind, TestKind, benchKind}
)

type program struct{ src, binary string }

func mayBeProgram(rel, src string) bool {
	switch path.Ext(src) {
	case scriptExt:
		return true
	case "":
		return slices.Contains(scriptDirs, path.Base(path.Dir(path.Join(rel, src))))
	}
	return false
}

type packagePrograms struct {
	args    language.GenerateArgs
	runs    []program
	stopped []string
}

func binaryName(src string) (string, error) {
	target, err := common.Normalize(strings.TrimSuffix(path.Base(src), scriptExt))
	return common.BinaryName(target), err
}

func findPrograms(args language.GenerateArgs) (packagePrograms, error) {
	found := packagePrograms{args: args}
	for _, src := range slices.Sorted(slices.Values(args.RegularFiles)) {
		if !mayBeProgram(args.Rel, src) {
			continue
		}
		if path.Ext(src) == "" {
			content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(src)))
			if err != nil {
				return found, err
			}
			if !perlInterpreter.MatchString(common.Shebang(content)) {
				found.stopped = append(found.stopped, src)
				continue
			}
		}
		binary, err := binaryName(src)
		if err != nil {
			return found, err
		}
		p := program{src: src, binary: binary}
		if existing := common.ExistingRule(args.File, BinaryKind, p.binary); existing != nil && runsOnly(args.File, existing, src) {
			found.runs = slices.Insert(found.runs, 0, p)
		} else {
			found.runs = append(found.runs, p)
		}
	}
	return found, nil
}

func (w packagePrograms) stale(r *rule.Rule) bool {
	srcs := common.LocalSources(w.args.File, r, "srcs")
	if len(srcs) != 1 || r.Attr("main") != nil || !mayBeProgram(w.args.Rel, srcs[0]) {
		return false
	}
	binary, err := binaryName(srcs[0])
	return err == nil && r.Name() == binary && common.UntouchedBinary(w.args, perlKinds, r) &&
		(slices.Contains(w.stopped, srcs[0]) || !common.HasSourceOnDisk(w.args, r))
}

func runsOnly(file *rule.File, r *rule.Rule, src string) bool {
	main := common.LocalSources(file, r, "main")
	return slices.Equal(common.LocalSources(file, r, "srcs"), []string{src}) && (r.Attr("main") == nil || slices.Equal(main, []string{src}))
}

func covered(file *rule.File, p program) bool {
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		if !slices.Contains(coveringKinds, r.Kind()) || r.Kind() == BinaryKind && r.Name() == p.binary && runsOnly(file, r, p.src) {
			return false
		}
		return slices.Contains(common.LocalSources(file, r, "srcs"), p.src) || slices.Contains(common.LocalSources(file, r, "main"), p.src)
	})
}

func (w packagePrograms) plan() []common.PlannedRule {
	args := w.args
	var planned []common.PlannedRule
	for _, p := range w.runs {
		existing := common.ExistingRule(args.File, BinaryKind, p.binary)
		holder, own := common.OwnMain(args, perlKinds, existing, p.src, func(src string) bool {
			if slices.Contains(args.RegularFiles, src) {
				return w.stale(existing) || slices.ContainsFunc(w.runs, func(other program) bool {
					return other.src == src && other.binary == p.binary && runsOnly(args.File, existing, src)
				})
			}
			return mayBeProgram(args.Rel, src)
		})
		if own || covered(args.File, p) {
			continue
		}
		if holder == nil && existing != nil && len(common.LocalSources(args.File, existing, "srcs")) > 1 {
			holder = existing
		}
		binary := common.PlanSources(BinaryKind, p.binary, path.Join(args.Rel, p.src), []string{p.src}, ParseImports)
		binary.Holder = holder
		planned = append(planned, binary)
	}
	return planned
}
