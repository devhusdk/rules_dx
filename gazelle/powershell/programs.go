package powershell

import (
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

const interpreter = "pwsh"

func packagePrograms(args language.GenerateArgs, present map[string]bool, rep common.Reporter) ([]common.Program, bool) {
	scripts := make(map[string]Script)
	sourced := make(map[string]bool)
	var mains []string
	for _, name := range slices.Sorted(slices.Values(args.RegularFiles)) {
		if !isScript(name) && !isModuleFile(name) {
			continue
		}
		content, script, ok := readContent(args, name, rep)
		if !ok {
			return nil, false
		}
		scripts[name] = script
		for _, sibling := range script.Siblings {
			sourced[sibling] = true
		}
		if isScript(name) && common.Shebang(content) == interpreter {
			mains = append(mains, name)
		}
	}
	var programs []common.Program
	for _, main := range mains {
		if sourced[main] {
			continue
		}
		target, err := common.Normalize(strings.ToLower(strings.TrimSuffix(main, scriptExt)))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "powershell: %s: %s: %v", args.Rel, main, err)
			return nil, false
		}
		srcs := map[string]bool{main: true}
		for queue := []string{main}; len(queue) > 0; queue = queue[1:] {
			for _, sibling := range scripts[queue[0]].Siblings {
				if !srcs[sibling] && present[sibling] && isScript(sibling) {
					srcs[sibling] = true
					queue = append(queue, sibling)
				}
			}
		}
		programs = append(programs, common.Program{Source: main, Binary: common.BinaryName(target), Srcs: slices.Sorted(maps.Keys(srcs))})
	}
	return programs, true
}

func planPrograms(args language.GenerateArgs, kinds map[string]rule.KindInfo, programs []common.Program) []common.PlannedRule {
	return common.ProgramSpec{
		Kind:          BinaryKind,
		CoveringKinds: []string{BinaryKind, LibraryKind, TestKind},
		MayBeProgram:  func(src string) bool { return path.Ext(src) == scriptExt },
	}.Plan(args, kinds, programs)
}

func scriptImports(args language.GenerateArgs, files []string, rep common.Reporter) ([]string, bool) {
	set := make(map[string]bool)
	for _, file := range files {
		script, ok := readScript(args, file, rep)
		if !ok {
			return nil, false
		}
		for _, name := range script.Imports {
			set[name] = true
		}
	}
	return slices.Sorted(maps.Keys(set)), true
}
