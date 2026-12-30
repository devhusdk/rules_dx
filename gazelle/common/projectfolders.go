package common

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type ProjectFolders struct {
	Exts    []string
	Outputs []string
	IsRoot  func(c *config.Config, rel string) bool
	Outside func(c *config.Config, rel string) bool

	fileExt string
	circles *sourceCircles
	sets    *SourceSets
	trees   []string
	closes  func(c *config.Config, root string, files []string) bool
}

type projectSources struct {
	files   []string
	folders map[string]bool
	err     error
}

func (s *projectSources) add(root, file string) {
	s.files = append(s.files, file)
	for folder := range Parents(file) {
		if folder != "" {
			s.folders[path.Join(root, folder)] = true
		}
	}
}

var projectFolders []*ProjectFolders

func RegisterProjectFolders(p *ProjectFolders) { projectFolders = append(projectFolders, p) }

func NewProjectFolders(fileExt string, exts, outputs []string) *ProjectFolders {
	return &ProjectFolders{
		Exts:    exts,
		Outputs: outputs,
		IsRoot: func(c *config.Config, rel string) bool {
			return HasFileWithExt(c, rel, fileExt)
		},
		fileExt: fileExt,
	}
}

type projectReference struct {
	name, dir string
	linked    bool
}

func (p *ProjectFolders) references(args language.GenerateArgs) (found []projectReference, file string, err error) {
	for _, file = range args.RegularFiles {
		if strings.Contains(file, "/") || !strings.HasSuffix(file, p.fileExt) {
			continue
		}
		project, readErr := readDotnetProject(filepath.Join(args.Dir, file))
		if readErr != nil {
			return nil, file, readErr
		}
		linked := project.linked(args.Rel)
		for _, target := range project.referenced(args.Rel) {
			found = append(found, projectReference{name: strings.TrimSuffix(path.Base(target), p.fileExt), dir: strings.TrimPrefix(path.Dir(target), "."), linked: slices.Contains(linked, target) && strings.HasSuffix(target, p.fileExt)})
		}
	}
	return found, "", nil
}

func (p *ProjectFolders) fileStem(files []string) string {
	for _, file := range files {
		if stem, ok := strings.CutSuffix(file, p.fileExt); ok && p.fileExt != "" && !strings.Contains(file, "/") {
			return stem
		}
	}
	return ""
}

func (p *ProjectFolders) root(c *config.Config, rel string) (string, bool) {
	if p.Outside != nil && p.Outside(c, rel) {
		return "", false
	}
	if root, mixed := p.mixedRoot(c, rel); mixed {
		return root, true
	}
	if p.joinedRoots(c, rel) != nil {
		return rel, true
	}
	for dir := range Ancestors(rel) {
		if p.IsRoot(c, dir) {
			if base, joined := p.joinedBase(c, dir); joined {
				return base, true
			}
			return dir, p.closes == nil || joinsCircles(c, dir)
		}
		if HasBuildFile(c, dir) {
			break
		}
	}
	return "", false
}

func (p *ProjectFolders) sources(c *config.Config, root string) projectSources {
	return Cached(c, "project"+p.Exts[0], root, func() projectSources {
		if m := p.mixtureOfSet(c, root); m != nil {
			return p.setSources(c, root, setRoots(c, root, m.into))
		}
		if roots := p.joinedRoots(c, root); roots != nil {
			return p.setSources(c, root, roots)
		}
		found := projectSources{folders: make(map[string]bool)}
		found.err = p.walk(c, root, func(name string) {
			if strings.Contains(name, "/") && HasExt(name, p.Exts) {
				found.add(root, name)
			}
		})
		return found
	})
}

func (p *ProjectFolders) walk(c *config.Config, root string, file func(name string)) error {
	excluded := excludedBelow(c, root)
	return WalkFollow(os.DirFS(absPath(c, root)), ".", func(name string, dir bool) error {
		rel := path.Join(root, name)
		if excluded(rel) {
			if dir {
				return fs.SkipDir
			}
			return nil
		}
		if dir {
			if strings.HasPrefix(path.Base(name), ".") || slices.Contains(p.Outputs, name) || HasBuildFile(c, rel) || p.IsRoot(c, rel) || p.Outside != nil && p.Outside(c, rel) {
				return fs.SkipDir
			}
			return nil
		}
		file(name)
		return nil
	})
}

func (p *ProjectFolders) argsOf(c *config.Config, root string) (language.GenerateArgs, bool) {
	entries, err := readDir(c, root)
	sources := p.sources(c, root)
	excluded := excludedBelow(c, root)
	if err != nil || sources.err != nil || excluded(root) || !p.IsRoot(c, root) {
		return language.GenerateArgs{}, false
	}
	files := slices.Clone(sources.files)
	for _, entry := range entries {
		if !entry.IsDir() && !excluded(path.Join(root, entry.Name())) {
			files = append(files, entry.Name())
		}
	}
	return language.GenerateArgs{Config: c, Dir: absPath(c, root), Rel: root, File: BuildFile(c, root), RegularFiles: files}, true
}

func ProjectLibraryName(args language.GenerateArgs) (string, error) {
	return dirLibraryName(args, SingleDirSpec{DirName: DirTargetName})
}

func (p *ProjectFolders) owner(c *config.Config, rel string) (string, bool) {
	root, ok := p.root(c, rel)
	if !ok || p.leavesOut(c, rel) || root == rel || !p.sources(c, root).folders[rel] {
		return "", false
	}
	name, err := ProjectLibraryName(language.GenerateArgs{Config: c, Rel: root, File: BuildFile(c, root)})
	if err != nil {
		return "", false
	}
	return fmt.Sprintf("//%s:%s", root, name), true
}

func (p *ProjectFolders) Join(args language.GenerateArgs, kinds map[string]rule.KindInfo, languageName string, rep Reporter) (joined language.GenerateArgs, mixed, ok bool) {
	if p.leavesOut(args.Config, args.Rel) {
		if p.sets != nil && androidInstrumented(args.Rel) {
			p.noticeInstrumented(args)
		}
		return args, false, false
	}
	if p.circles != nil && slices.ContainsFunc(args.RegularFiles, func(name string) bool { return HasExt(name, p.Exts) }) {
		if project := buildCode(args.Config, args.Rel); project.err != nil {
			FailRead(rep.Fail, languageName, args.Rel, project.file, project.err)
			return args, false, false
		}
		if module, _, found := mavenModule(args.Rel); found {
			if excludes := mavenExcludesOf(args.Config, module); excludes.err != nil {
				FailRead(rep.Fail, languageName, args.Rel, excludes.file, excludes.err)
				return args, false, false
			}
		}
	}
	root, found := p.root(args.Config, args.Rel)
	if !found {
		return args, false, true
	}
	if root != args.Rel {
		return args, false, false
	}
	sources := p.sources(args.Config, root)
	if sources.err != nil {
		FailRead(rep.Fail, languageName, args.Rel, unreadFile(sources.err), sources.err)
		return args, false, false
	}
	files := sources.files
	if m := p.mixtureOf(args.Config, root); m != nil && m.into == p {
		files = slices.Clone(files)
		for file := range m.files {
			if strings.Contains(file, "/") {
				files = append(files, file)
			}
		}
	}
	args.RegularFiles = slices.Concat(args.RegularFiles, Placeable(args, kinds, files))
	slices.Sort(args.RegularFiles)
	args.RegularFiles = slices.Compact(args.RegularFiles)
	return args, len(files) > 0, true
}

func unreadFile(err error) string {
	if failed, isPath := errors.AsType[*fs.PathError](err); isPath {
		return failed.Path
	}
	return "."
}

func (p *ProjectFolders) noticeInstrumented(args language.GenerateArgs) {
	for _, name := range args.RegularFiles {
		if HasExt(name, p.Exts) {
			NoticeSkippedFile(path.Join(args.Rel, name), "is in no target: it is an Android instrumented test, which runs on a device, and dx does not build those")
		}
	}
}

func projectOwner(c *config.Config, rel string) (string, bool) {
	for _, p := range projectFolders {
		if owner, ok := p.owner(c, rel); ok {
			return owner, true
		}
	}
	return "", false
}
