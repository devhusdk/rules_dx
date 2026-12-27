package common

import (
	"path"
	"slices"

	"github.com/bazelbuild/bazel-gazelle/config"
)

type SourceSets struct {
	Base    func(c *config.Config, root string) string
	Roots   func(c *config.Config, base string) []string
	LeftOut func(c *config.Config, rel string) bool
}

func (p *ProjectFolders) WithSourceSets(sets *SourceSets) *ProjectFolders {
	p.sets = sets
	return p
}

func (p *ProjectFolders) leavesOut(c *config.Config, rel string) bool {
	return p.sets != nil && p.sets.LeftOut != nil && p.sets.LeftOut(c, rel) || p.circles != nil && buildCode(c, rel).found
}

func (p *ProjectFolders) joinedRoots(c *config.Config, base string) []string {
	if p.sets == nil {
		return nil
	}
	return Cached(c, "joinedroots"+p.Exts[0], base, func() []string {
		roots := slices.DeleteFunc(p.sets.Roots(c, base), func(root string) bool {
			rel := path.Join(base, root)
			_, err := readDir(c, rel)
			return err != nil || HasBuildFile(c, rel) || Excluded(c, rel) || p.leavesOut(c, rel) || p.mixtureOf(c, rel) != nil || p.mixtureOf(c, path.Dir(rel)) != nil
		})
		if len(roots) < 2 || p.mixtureOf(c, base) != nil || !p.crossesRoots(c, base, roots) {
			return nil
		}
		return roots
	})
}

func (p *ProjectFolders) crossesRoots(c *config.Config, base string, roots []string) bool {
	if _, listed := p.claimedAt(c, base, p.filesAt(c, base, roots)); listed {
		return true
	}
	var sources []circleSource
	for _, root := range roots {
		rel := path.Join(base, root)
		if p.declaresModule(c, rel) && !p.holdsTests(c, rel) {
			return true
		}
		joins := joinsCircles(c, rel)
		shared := p.sharedTests(c, rel)
		for _, file := range p.filesAt(c, rel, nil) {
			src, ok := p.circles.load(absPath(c, rel), file, p.Exts, shared)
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
	base := p.sets.Base(c, root)
	return base, slices.ContainsFunc(p.joinedRoots(c, base), func(joined string) bool { return path.Join(base, joined) == root })
}
