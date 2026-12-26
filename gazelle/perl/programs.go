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

func packagePrograms(args language.GenerateArgs) ([]program, error) {
	var programs []program
	for _, src := range slices.Sorted(slices.Values(args.RegularFiles)) {
		if !mayBeProgram(args.Rel, src) {
			continue
		}
		if path.Ext(src) == "" {
			content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(src)))
			if err != nil {
				return nil, err
			}
			if !perlInterpreter.MatchString(common.Shebang(content)) {
				continue
			}
		}
		target, err := common.Normalize(strings.TrimSuffix(path.Base(src), scriptExt))
		if err != nil {
			return nil, err
		}
		p := program{src: src, binary: common.BinaryName(target)}
		if existing := common.ExistingRule(args.File, BinaryKind, p.binary); existing != nil && runsOnly(args.File, existing, src) {
			programs = slices.Insert(programs, 0, p)
		} else {
			programs = append(programs, p)
		}
	}
	return programs, nil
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

func planPrograms(args language.GenerateArgs, programs []program) []common.PlannedRule {
	var planned []common.PlannedRule
	for _, p := range programs {
		existing := common.ExistingRule(args.File, BinaryKind, p.binary)
		holder, own := common.OwnMain(args, perlKinds, existing, p.src, func(src string) bool {
			if slices.Contains(args.RegularFiles, src) {
				return slices.ContainsFunc(programs, func(other program) bool {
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
