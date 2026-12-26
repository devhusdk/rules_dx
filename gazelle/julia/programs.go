package julia

import (
	"fmt"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const sourceExt = ".jl"

func mayBeProgram(src string) bool {
	return path.Ext(src) == sourceExt && !strings.HasSuffix(src, "_test.jl") && src != path.Base(TestEntry)
}

func listedByPackage(args language.GenerateArgs) (bool, error) {
	for dir := range common.Ancestors(args.Rel) {
		manifest := path.Join(dir, ProjectFile)
		if !common.IsFile(args.Config, manifest) {
			continue
		}
		content, err := common.ReadSource(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(manifest)))
		if err != nil {
			return false, err
		}
		project, err := ParseProject(manifest, content)
		if err != nil {
			return false, err
		}
		if project.Name != "" {
			first, _, _ := strings.Cut(strings.TrimPrefix(strings.TrimPrefix(args.Rel, dir), "/"), "/")
			return slices.Contains([]string{SrcDir, ExtDir, TestDir}, first), nil
		}
		if path.Base(dir) != TestDir {
			return false, nil
		}
	}
	return false, nil
}

func packagePrograms(args language.GenerateArgs, kinds map[string]rule.KindInfo) ([]common.Program, error) {
	sources := make(map[string]source)
	read := func(src string) (source, error) {
		if parsed, ok := sources[src]; ok {
			return parsed, nil
		}
		content, err := common.ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			return source{}, err
		}
		sources[src] = parseSource(content)
		return sources[src], nil
	}
	candidates := slices.DeleteFunc(slices.Sorted(slices.Values(args.RegularFiles)), func(src string) bool { return !mayBeProgram(src) })
	var programs []common.Program
	for _, src := range candidates {
		parsed, err := read(src)
		if err != nil {
			return nil, err
		}
		if !parsed.program {
			continue
		}
		target, err := common.Normalize(strings.TrimSuffix(src, sourceExt))
		if err != nil {
			return nil, err
		}
		p := common.Program{Source: src, Binary: common.BinaryName(target)}
		if err = addSource(&p, args, kinds, src, read); err != nil {
			return nil, err
		}
		slices.Sort(p.Srcs)
		programs = append(programs, p)
	}
	if len(programs) == 0 {
		return nil, nil
	}
	if inPackage, err := listedByPackage(args); inPackage || err != nil {
		return nil, err
	}
	return programs, nil
}

func addSource(p *common.Program, args language.GenerateArgs, kinds map[string]rule.KindInfo, src string, read func(src string) (source, error)) error {
	parsed, err := read(src)
	if err != nil {
		return err
	}
	p.Srcs = append(p.Srcs, src)
	for _, included := range parsed.includes {
		file := path.Clean(included.file)
		switch {
		case slices.Contains(p.Srcs, file) && included.literal:
		case !included.literal:
			p.Blocked = fmt.Sprintf("%s includes a file whose name is not a plain string; write the %s by hand", src, BinaryKind)
			return nil
		case strings.Contains(file, "/") || !common.IsFile(args.Config, path.Join(args.Rel, file)):
			p.Blocked = fmt.Sprintf("%s includes %q, which is not a file in the same folder; write the %s by hand", src, included.file, BinaryKind)
			noticeMissingInclude(args, kinds, *p, src, file)
			return nil
		default:
			if err = addSource(p, args, kinds, file, read); err != nil || p.Blocked != "" {
				return err
			}
		}
	}
	return nil
}

func noticeMissingInclude(args language.GenerateArgs, kinds map[string]rule.KindInfo, p common.Program, src, file string) {
	if args.File == nil || !common.NewEntries(args, kinds).Gone(file) {
		return
	}
	for _, r := range args.File.Rules {
		srcs := common.LocalSources(args.File, r, "srcs")
		if r.Kind() == BinaryKind && slices.Contains(srcs, p.Source) && slices.Contains(srcs, file) {
			common.NoticeBroken(args.File, r, fmt.Sprintf("%s includes %s, which does not exist", path.Join(args.Rel, src), path.Join(args.Rel, file)))
		}
	}
}

func planPrograms(args language.GenerateArgs, kinds map[string]rule.KindInfo, programs []common.Program) []common.PlannedRule {
	return common.ProgramSpec{
		Kind:          BinaryKind,
		CoveringKinds: []string{BinaryKind, LibraryKind, TestKind, benchKind},
		FindsSrcs:     true,
		MayBeProgram:  mayBeProgram,
		Parse:         func(content []byte) []string { return parseSource(content).imports },
	}.Plan(args, kinds, programs)
}
