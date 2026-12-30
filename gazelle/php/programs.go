package php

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
	scriptDirs     = []string{"bin", "script", "scripts"}
	phpInterpreter = regexp.MustCompile(`^php[0-9.]*$`)
)

func mayBeProgram(args language.GenerateArgs, dev composerDev, src string) bool {
	if isTestSource(path.Base(src)) || hasDir(src, testDirs) {
		return false
	}
	switch path.Ext(src) {
	case ".php":
		return true
	case "":
		return dev.runs(path.Join(args.Rel, src)) || slices.Contains(scriptDirs, path.Base(path.Dir(path.Join(args.Rel, src))))
	}
	return false
}

func hasDir(file string, dirs []string) bool {
	parts := strings.Split(file, "/")
	return slices.ContainsFunc(parts[:len(parts)-1], func(dir string) bool { return slices.Contains(dirs, dir) })
}

func programSources(args language.GenerateArgs, dev composerDev, sources []string) ([]string, error) {
	var programs []string
	candidates := slices.Concat(sources, args.RegularFiles)
	slices.Sort(candidates)
	for _, src := range slices.Compact(candidates) {
		if !mayBeProgram(args, dev, src) {
			continue
		}
		if !dev.runs(path.Join(args.Rel, src)) {
			content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(src)))
			if err != nil {
				return nil, err
			}
			if !phpInterpreter.MatchString(common.Shebang(content)) {
				continue
			}
		}
		programs = append(programs, src)
	}
	return programs, nil
}

func (p packageSources) planPrograms(args language.GenerateArgs, kinds map[string]rule.KindInfo) ([]common.PlannedRule, error) {
	var programs []common.Program
	for _, src := range p.programs {
		target, err := common.Normalize(strings.TrimSuffix(path.Base(src), ".php"))
		if err != nil {
			return nil, err
		}
		programs = append(programs, common.Program{Source: src, Binary: common.BinaryName(target), Srcs: []string{src}})
	}
	if libName, err := common.PackageLibraryName(args, languageName, kinds); err == nil {
		args = common.WithoutRules(args, func(r *rule.Rule) bool {
			return r.Kind() == LibraryKind && (r.Name() == libName || r.Name() == libName+supportSuffix)
		})
	}
	return common.ProgramSpec{
		Kind:          BinaryKind,
		CoveringKinds: []string{BinaryKind, LibraryKind, TestKind},
		MayBeProgram:  func(src string) bool { return mayBeProgram(args, p.dev, src) },
		Parse:         parseImports,
	}.Plan(args, kinds, programs), nil
}
