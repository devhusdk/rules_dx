package perl

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	scriptDirs      = []string{"bin", "script"}
	perlInterpreter = regexp.MustCompile(`^perl[0-9.]*$`)
)

func mayBeProgram(rel, src string) bool {
	if path.Ext(src) == "" {
		return slices.Contains(scriptDirs, path.Base(path.Dir(path.Join(rel, src))))
	}
	return slices.Contains(programExts, path.Ext(src))
}

func packagePrograms(args language.GenerateArgs) ([]common.Program, error) {
	var programs []common.Program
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
		target, err := common.Normalize(strings.TrimSuffix(path.Base(src), path.Ext(src)))
		if err != nil {
			return nil, err
		}
		programs = append(programs, common.Program{Source: src, Binary: common.BinaryName(target), Srcs: []string{src}})
	}
	return programs, nil
}

func planPrograms(args language.GenerateArgs, programs []common.Program) []common.PlannedRule {
	return common.ProgramSpec{
		Kind:          BinaryKind,
		CoveringKinds: []string{BinaryKind, LibraryKind, TestKind, benchKind},
		MayBeProgram:  func(src string) bool { return mayBeProgram(args.Rel, src) },
		Parse:         ParseImports,
	}.Plan(args, perlKinds, programs)
}
