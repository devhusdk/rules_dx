package common

import (
	"cmp"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

type fileLibrary struct{ kind, name string }

var fileLibraries = map[fileLibrary]bool{}

func RegisterFileLibrary(kind, name string) { fileLibraries[fileLibrary{kind, name}] = true }

func isFileLibrary(r *rule.Rule) bool { return fileLibraries[fileLibrary{r.Kind(), r.Name()}] }

const runScopeKey = "dx_run_scope"

func SetRunScope(c *config.Config, inRun func(rel string) bool) { c.Exts[runScopeKey] = inRun }

func InRun(c *config.Config, rel string) bool {
	scope, limited := c.Exts[runScopeKey].(func(string) bool)
	return !limited || scope(rel)
}

type HeldEntries func(entry string) bool

var heldEntries []func(args language.GenerateArgs) map[string]HeldEntries

func RegisterHeldEntries(byRule func(args language.GenerateArgs) map[string]HeldEntries) {
	heldEntries = append(heldEntries, byRule)
}

func entriesHeld(c *config.Config, dir string, file *rule.File) map[string]HeldEntries {
	held := make(map[string]HeldEntries)
	if InRun(c, dir) {
		for _, byRule := range heldEntries {
			maps.Copy(held, byRule(language.GenerateArgs{Config: c, Dir: absPath(c, dir), Rel: dir, File: file}))
		}
	}
	return held
}

var folderOwners []func(c *config.Config, rel string) (string, bool)

func RegisterFolderOwner(owner func(c *config.Config, rel string) (string, bool)) {
	folderOwners = append(folderOwners, owner)
}

func AncestorOwner(c *config.Config, rel string) (string, bool) {
	for dir := range Parents(rel) {
		if name, ok := claimedDirs(c, dir)[rel]; ok {
			return fmt.Sprintf("//%s:%s", dir, name), true
		}
	}
	for _, owner := range folderOwners {
		if name, ok := owner(c, rel); ok {
			return name, true
		}
	}
	return projectOwner(c, rel)
}

func claimedDirs(c *config.Config, dir string) map[string]string {
	return Cached(c, "claims", dir, func() map[string]string { return loadClaimedDirs(c, dir) })
}

const plannedBuildsKey = "dx_planned_builds"

type plannedBuild struct {
	path    string
	content []byte
}

func WithBuildFile(c *config.Config, file *rule.File) *config.Config {
	with := c.Clone()
	planBuildFile(with, file)
	with.Exts[dirCacheKey] = listingsOf(c)
	return with
}

func planBuildFile(c *config.Config, file *rule.File) {
	builds := map[string]plannedBuild{}
	if before, ok := c.Exts[plannedBuildsKey].(map[string]plannedBuild); ok {
		maps.Copy(builds, before)
	}
	builds[file.Pkg] = *planned(file)
	c.Exts[plannedBuildsKey] = builds
}

func planned(file *rule.File) *plannedBuild {
	file.Sync()
	return &plannedBuild{file.Path, build.FormatWithoutRewriting(file.File)}
}

func (b plannedBuild) load(dir string) *rule.File {
	file, err := rule.LoadData(b.path, dir, b.content)
	if err != nil {
		return nil
	}
	return file
}

func BuildFile(c *config.Config, dir string) *rule.File {
	file := loadBuildFile(c, dir)
	if file == nil {
		return nil
	}
	var kindMaps []map[string]config.MappedKind
	if dir != "" {
		kindMaps = folderMacrosAt(c, parentDir(dir)).kindMaps
	}
	kindMaps = withKindMap(kindMaps, file)
	for i, r := range file.Rules {
		written := r.Kind()
		kind := written
		for _, kindMap := range slices.Backward(kindMaps) {
			if kind = plainKind(kindMap, written); kind != written {
				break
			}
		}
		if kind != r.Kind() {
			file.Rules[i] = withKind(r, kind)
		}
	}
	return file
}

type folderMacros struct {
	config   *config.Config
	kindMaps []map[string]config.MappedKind
	moved    *plannedBuild
}

func folderMacrosAt(c *config.Config, dir string) folderMacros {
	return Cached(c, "folder macros", dir, func() folderMacros {
		var there folderMacros
		if dir == "" {
			there.config = c.Clone()
			there.config.KindMap, there.config.AliasMap, there.config.MapsKinds = nil, nil, false
			delete(there.config.Exts, mappedMacrosKey)
			delete(there.config.Exts, keptMacrosKey)
		} else {
			above := folderMacrosAt(c, parentDir(dir))
			there = folderMacros{config: above.config.Clone(), kindMaps: above.kindMaps}
		}
		file := readBuildFile(c, dir)
		if file == nil {
			return there
		}
		for _, d := range file.Directives {
			if fields := strings.Fields(d.Value); d.Key == "alias_kind" && len(fields) == 2 {
				if there.config.AliasMap == nil {
					there.config.AliasMap = make(map[string]string)
				}
				there.config.AliasMap[fields[0]] = fields[1]
			}
		}
		there.kindMaps = withKindMap(there.kindMaps, file)
		if len(there.kindMaps) == 0 {
			return there
		}
		there.config.KindMap, there.config.MapsKinds = maps.Clone(there.kindMaps[len(there.kindMaps)-1]), true
		if FollowMappedMacros(there.config, file) {
			there.moved = planned(file)
		}
		return there
	})
}

func (there folderMacros) apply(c *config.Config) *config.Config {
	if len(there.kindMaps) == 0 && len(c.KindMap) == 0 {
		return c
	}
	in := c.Clone()
	in.KindMap, in.AliasMap, in.MapsKinds = there.config.KindMap, there.config.AliasMap, there.config.MapsKinds
	in.Exts[mappedMacrosKey], in.Exts[keptMacrosKey] = there.config.Exts[mappedMacrosKey], there.config.Exts[keptMacrosKey]
	return in
}

func withFolderKinds(c *config.Config, rel string) *config.Config {
	if c == nil {
		return nil
	}
	if there, elsewhere := otherFolderMacros(c, rel); elsewhere {
		return there.apply(c)
	}
	return c
}

func otherFolderMacros(c *config.Config, rel string) (there folderMacros, elsewhere bool) {
	if configured, ok := c.Exts[excludesKey].(excludeConfig); !ok || configured.rel == rel {
		return folderMacros{}, false
	}
	there = folderMacrosAt(c, rel)
	return there, len(there.kindMaps) > 0 || len(c.KindMap) > 0
}

func withKindMap(above []map[string]config.MappedKind, file *rule.File) []map[string]config.MappedKind {
	if file == nil {
		return above
	}
	kindMap := make(map[string]config.MappedKind)
	for _, d := range file.Directives {
		if fields := strings.Fields(d.Value); d.Key == "map_kind" && len(fields) == 3 {
			kindMap[fields[0]] = config.MappedKind{FromKind: fields[0], KindName: fields[1], KindLoad: fields[2]}
		}
	}
	if len(kindMap) == 0 {
		return above
	}
	if len(above) > 0 {
		inherited := maps.Clone(above[len(above)-1])
		maps.Copy(inherited, kindMap)
		kindMap = inherited
	}
	return append(slices.Clip(above), kindMap)
}

func loadBuildFile(c *config.Config, dir string) *rule.File {
	if moved := folderMacrosAt(c, dir).moved; moved != nil {
		return moved.load(dir)
	}
	return readBuildFile(c, dir)
}

func readBuildFile(c *config.Config, dir string) *rule.File {
	if builds, ok := c.Exts[plannedBuildsKey].(map[string]plannedBuild); ok {
		if build, found := builds[dir]; found {
			if file := build.load(dir); file != nil {
				return file
			}
		}
	}
	for _, name := range c.ValidBuildFileNames {
		if file, err := rule.LoadFile(filepath.Join(absPath(c, dir), name), dir); err == nil {
			return file
		}
	}
	return nil
}

func loadClaimedDirs(c *config.Config, dir string) map[string]string {
	file := BuildFile(c, dir)
	if file == nil {
		return nil
	}
	claimed := make(map[string]string)
	claimFor := func(owner, src string) {
		name, local := LocalSource(dir, src)
		if !local || path.IsAbs(name) {
			return
		}
		for parent := range Parents(path.Clean(name)) {
			owned := path.Join(dir, parent)
			if _, ok := claimed[owned]; !ok && parent != "" {
				claimed[owned] = owner
			}
		}
	}
	for _, src := range slices.Sorted(maps.Keys(exportedFiles(file))) {
		claimFor(src, src)
	}
	heldBy := entriesHeld(c, dir, file)
	for _, r := range file.Rules {
		if isFileLibrary(r) && InRun(c, dir) {
			continue
		}
		claim := func(src string) { claimFor(r.Name(), src) }
		held := heldBy[r.Name()]
		if tree := r.AttrString(sourceDirAttr); tree != "" {
			for _, owned := range treeDirs(c, dir, tree) {
				if _, ok := claimed[owned]; !ok {
					claimed[owned] = r.Name()
				}
			}
		}
		for _, key := range r.AttrKeys() {
			build.Walk(r.Attr(key), func(x build.Expr, _ []build.Expr) {
				switch x := x.(type) {
				case *build.StringExpr:
					if held == nil || held(x.Value) {
						claim(x.Value)
					}
				case *build.CallExpr:
					for _, src := range globbedByDir(file, x) {
						claim(src)
					}
				}
			})
		}
	}
	return claimed
}

func namedByRule(args language.GenerateArgs, target, ownKind string) bool {
	named := func(dir string, file *rule.File) bool {
		if file == nil {
			return false
		}
		found := false
		is := func(src string) {
			name, local := LocalSource(dir, src)
			found = found || local && path.Join(dir, name) == target
		}
		for _, r := range file.Rules {
			if r.Kind() == ownKind {
				continue
			}
			for _, key := range r.AttrKeys() {
				build.Walk(r.Attr(key), func(x build.Expr, _ []build.Expr) {
					switch x := x.(type) {
					case *build.StringExpr:
						is(x.Value)
					case *build.CallExpr:
						for _, src := range globbedByDir(file, x) {
							is(src)
						}
					}
				})
			}
		}
		return found
	}
	if named(args.Rel, args.File) {
		return true
	}
	for dir := range Parents(args.Rel) {
		if named(dir, BuildFile(args.Config, dir)) {
			return true
		}
	}
	return false
}

// Why: a rule with this attribute globs the whole tree, and a BUILD file below it would take files out of that glob.
const sourceDirAttr = "source_dir"

func treeDirs(c *config.Config, dir, tree string) []string {
	root, local := LocalSource(dir, tree)
	root = path.Clean(root)
	if !local || root == "." || !filepath.IsLocal(root) || HasBuildFile(c, path.Join(dir, root)) {
		return nil
	}
	dirs := []string{path.Join(dir, root)}
	err := WalkFollow(os.DirFS(absPath(c, dir)), root, func(name string, isDir bool) error {
		if !isDir {
			return nil
		}
		if HasBuildFile(c, path.Join(dir, name)) {
			return fs.SkipDir
		}
		dirs = append(dirs, path.Join(dir, name))
		return nil
	})
	if err != nil {
		return nil
	}
	return dirs
}

type AncestorOwnedNotice struct {
	Package string `json:"package"`
	Rule    string `json:"rule"`
}

var ancestorNotices noticeQueue[AncestorOwnedNotice]

func NoticeAncestorOwned(rel, owner string) {
	ancestorNotices.add(AncestorOwnedNotice{Package: rel, Rule: owner})
}

func TakeAncestorOwned() []AncestorOwnedNotice {
	return ancestorNotices.take(func(a, b AncestorOwnedNotice) int {
		return cmp.Or(cmp.Compare(a.Package, b.Package), cmp.Compare(a.Rule, b.Rule))
	})
}
