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

var coveringKinds = []string{BinaryKind, LibraryKind, TestKind, benchKind}

type program struct {
	src     string
	binary  string
	srcs    []string
	imports []string
	blocked string
}

type plannedProgram struct {
	program
	rule   *rule.Rule
	holder *rule.Rule
}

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

func packagePrograms(args language.GenerateArgs) ([]program, error) {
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
	var programs []program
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
		p := program{src: src, binary: common.BinaryName(target)}
		if err = p.addSource(args, src, read); err != nil {
			return nil, err
		}
		slices.Sort(p.srcs)
		slices.Sort(p.imports)
		p.imports = slices.Compact(p.imports)
		if p.generated(args, common.ExistingRule(args.File, BinaryKind, p.binary)) {
			programs = slices.Insert(programs, 0, p)
		} else {
			programs = append(programs, p)
		}
	}
	if len(programs) == 0 {
		return nil, nil
	}
	if inPackage, err := listedByPackage(args); inPackage || err != nil {
		return nil, err
	}
	return programs, nil
}

func (p *program) addSource(args language.GenerateArgs, src string, read func(src string) (source, error)) error {
	parsed, err := read(src)
	if err != nil {
		return err
	}
	p.srcs = append(p.srcs, src)
	p.imports = append(p.imports, parsed.imports...)
	for _, included := range parsed.includes {
		file := path.Clean(included.file)
		switch {
		case slices.Contains(p.srcs, file) && included.literal:
		case !included.literal:
			p.blocked = fmt.Sprintf("%s includes a file whose name is not a plain string; write the %s by hand", src, BinaryKind)
			return nil
		case strings.Contains(file, "/") || !common.IsFile(args.Config, path.Join(args.Rel, file)):
			p.blocked = fmt.Sprintf("%s includes %q, which is not a file in the same folder; write the %s by hand", src, included.file, BinaryKind)
			return nil
		default:
			if err = p.addSource(args, file, read); err != nil || p.blocked != "" {
				return err
			}
		}
	}
	return nil
}

func mainSource(file *rule.File, r *rule.Rule) string {
	srcs := common.LocalSources(file, r, "main")
	if r.Attr("main") == nil {
		srcs = common.LocalSources(file, r, "srcs")
	}
	if len(srcs) != 1 {
		return ""
	}
	return srcs[0]
}

func (p *program) generated(args language.GenerateArgs, r *rule.Rule) bool {
	if r == nil || r.Kind() != BinaryKind || r.Name() != p.binary || common.HasComputedSources(r) || mainSource(args.File, r) != p.src {
		return false
	}
	entries := common.NewEntries(args, nil)
	return !slices.ContainsFunc(common.ExprSources(args.File, r.Attr("srcs")), func(src string) bool {
		name, local := common.LocalSource(args.Rel, src)
		return !local || !slices.Contains(p.srcs, name) && !entries.Gone(src)
	})
}

func listed(args language.GenerateArgs, r *rule.Rule, src string) bool {
	return slices.Contains(coveringKinds, r.Kind()) &&
		(slices.Contains(common.LocalSources(args.File, r, "srcs"), src) || slices.Contains(common.LocalSources(args.File, r, "main"), src))
}

func covered(args language.GenerateArgs, programs []program, p program) bool {
	return args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		return listed(args, r, p.src) && (p.blocked != "" || !slices.ContainsFunc(programs, func(other program) bool { return other.generated(args, r) }))
	})
}

func planPrograms(args language.GenerateArgs, kinds map[string]rule.KindInfo, programs []program) []plannedProgram {
	var planned []plannedProgram
	for _, p := range programs {
		existing := common.ExistingRule(args.File, BinaryKind, p.binary)
		holder, own := common.OwnMain(args, kinds, existing, p.src, func(src string) bool {
			if slices.Contains(args.RegularFiles, src) {
				return slices.ContainsFunc(programs, func(other program) bool { return other.src == src && other.generated(args, existing) })
			}
			return mayBeProgram(src)
		})
		if own || covered(args, programs, p) {
			continue
		}
		if holder == nil && existing != nil && mainSource(args.File, existing) == "" {
			holder = existing
		}
		binary := rule.NewRule(BinaryKind, p.binary)
		binary.SetAttr("srcs", p.srcs)
		if len(p.srcs) > 1 || existing != nil && existing.Attr("main") != nil {
			binary.SetAttr("main", p.src)
		}
		common.MarkFixtureTestonly(args, binary)
		planned = append(planned, plannedProgram{rule: binary, holder: holder, program: p})
	}
	return planned
}

func lostProgram(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(*rule.Rule) bool {
	entries := common.NewEntries(args, kinds)
	return func(r *rule.Rule) bool {
		src := mainSource(args.File, r)
		if src == "" || !mayBeProgram(src) || !entries.Gone(src) || !entries.Unedited(r) {
			return false
		}
		target, err := common.Normalize(strings.TrimSuffix(src, sourceExt))
		return err == nil && r.Name() == common.BinaryName(target)
	}
}
