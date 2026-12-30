package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

type SourceSets struct {
	Base    func(c *config.Config, root string) string
	Roots   func(c *config.Config, base string) []string
	LeftOut func(c *config.Config, rel string) bool

	TestProject func(c *config.Config, root string) string
	TestRoots   func(c *config.Config, project string) []string
}

func (p *ProjectFolders) WithSourceSets(sets *SourceSets) *ProjectFolders {
	p.sets = sets
	return p
}

func (p *ProjectFolders) leavesOut(c *config.Config, rel string) bool {
	return p.sets != nil && (androidInstrumented(rel) || p.sets.LeftOut != nil && p.sets.LeftOut(c, rel)) || p.circles != nil && buildCode(c, rel).found
}

var instrumentedSets = []string{"androidTest", "androidInstrumentedTest", "androidDeviceTest"}

func androidInstrumented(rel string) bool {
	dirs := strings.Split(rel, "/")
	for i, dir := range dirs[1:] {
		if dirs[i] == "src" && slices.ContainsFunc(instrumentedSets, func(set string) bool {
			variant, ok := strings.CutPrefix(dir, set)
			return ok && (variant == "" || !StartsLower(variant))
		}) {
			return true
		}
	}
	return false
}

func (p *ProjectFolders) joinedRoots(c *config.Config, base string) []string {
	if p.sets == nil {
		return nil
	}
	return Cached(c, "joinedroots"+p.Exts[0], base, func() []string {
		roots := p.joinable(c, base, p.sets.Roots(c, base))
		if len(roots) < 2 || p.mixtureOf(c, base) != nil || p.joinedFurtherUp(c, base, roots) || !p.crossesRoots(c, base, roots) {
			return nil
		}
		if _, joined := p.testProject(c, path.Join(base, roots[0])); joined {
			return nil
		}
		return roots
	})
}

func (p *ProjectFolders) joinedFurtherUp(c *config.Config, base string, roots []string) bool {
	return slices.ContainsFunc(roots, func(root string) bool {
		rel := path.Join(base, root)
		outer := p.sets.Base(c, rel)
		return outer != base && slices.ContainsFunc(p.joinedRoots(c, outer), func(joined string) bool { return path.Join(outer, joined) == rel })
	})
}

func (p *ProjectFolders) joinable(c *config.Config, base string, roots []string) []string {
	return slices.DeleteFunc(roots, func(root string) bool {
		rel := path.Join(base, root)
		_, err := readDir(c, rel)
		return err != nil || HasBuildFile(c, rel) || Excluded(c, rel) || p.leavesOut(c, rel) || p.mixtureOf(c, rel) != nil || p.mixtureOf(c, path.Dir(rel)) != nil
	})
}

func (p *ProjectFolders) crossesRoots(c *config.Config, base string, roots []string) bool {
	if _, listed := p.claimedAt(c, base, p.filesAt(c, base, roots)); listed {
		return true
	}
	return p.closesRoots(c, base, roots, nil)
}

func (p *ProjectFolders) closesRoots(c *config.Config, base string, roots []string, sharedTests map[string]bool) bool {
	var sources []circleSource
	for _, root := range roots {
		rel := path.Join(base, root)
		if p.declaresModule(c, rel) && !p.holdsTests(c, rel) {
			return true
		}
		joins := joinsCircles(c, rel)
		shared := p.sharedTests(c, rel)
		for _, file := range p.filesAt(c, rel, nil) {
			src, ok := p.circles.load(absPath(c, rel), file, p.Exts, shared[file] || sharedTests[path.Join(root, file)])
			if !ok {
				continue
			}
			if src.src.Expects {
				return true
			}
			src.node = root
			if !joins {
				src.node = path.Join(root, path.Dir(file))
			}
			sources = append(sources, src)
		}
	}
	return circleAmong(sources)
}

func (p *ProjectFolders) joinedBase(c *config.Config, root string) (string, bool) {
	if p.sets == nil {
		return "", false
	}
	if project, joined := p.testProject(c, root); joined {
		return project, true
	}
	base := p.sets.Base(c, root)
	return base, slices.ContainsFunc(p.joinedRoots(c, base), func(joined string) bool { return path.Join(base, joined) == root })
}
