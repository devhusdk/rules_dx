package ownership

import (
	"bytes"
	_ "embed"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type nameList struct {
	Names    []string `json:"names"`
	Suffixes []string `json:"suffixes"`
}

func (l nameList) has(name string) bool {
	if common.IsTwirlTemplate(name) {
		return false
	}
	return slices.Contains(l.Names, name) || slices.ContainsFunc(l.Suffixes, func(suffix string) bool {
		return strings.HasSuffix(name, suffix) && name != suffix
	})
}

func isLeftover(class string) func(string) bool { return sourceExtensions.Leftovers[class].has }

//go:embed shells.txt
var shellsTXT string

var shells = strings.Fields(shellsTXT)

func startsShell(head []byte) bool { return slices.Contains(shells, common.Shebang(head)) }

func isShell(name string) bool { return isLeftover("shell")(name) || !strings.Contains(name, ".") }

const starlarkKind = "starlark_library"

var isHTML = isLeftover("html")

var templateTags = [][]byte{[]byte("{{"), []byte("{%"), []byte("<%")}

func hasTemplateTag(text []byte) bool {
	return slices.ContainsFunc(templateTags, func(tag []byte) bool { return bytes.Contains(text, tag) })
}

var shellFamily = family{kind: "shell_library", target: "shell_files", defs: "core:defs.bzl", isSource: isShell, isCertain: isLeftover("shell"), sniff: startsShell, besideUpstream: true, references: shellReferences}

var leftoverFamilies = []family{
	{kind: "go_module_library", target: "go_module_files", defs: "core:defs.bzl", isSource: isLeftover("go_module")},
	{kind: "json_library", target: "json_files", defs: "core:defs.bzl", isSource: isLeftover("json"), schemas: true},
	{kind: markdownKind, target: markdownName, defs: "core:defs.bzl", isSource: isLeftover("markdown")},
	shellFamily,
	{kind: starlarkKind, target: "starlark_files", defs: "core:defs.bzl", isSource: isLeftover("starlark")},
	{kind: "toml_library", target: "toml_files", defs: "core:defs.bzl", isSource: isLeftover("toml"), schemas: true},
	{kind: "css_library", target: "css_files", defs: "core:defs.bzl", isSource: isLeftover("css")},
	{kind: "elixir_library", target: "elixir_files", defs: "elixir:defs.bzl", isSource: isLeftover("elixir"), leavesOut: common.InMixOutput},
	{kind: "graphql_library", target: "graphql_files", defs: "core:defs.bzl", isSource: isLeftover("graphql")},
	{kind: htmlKind, target: htmlName, defs: "core:defs.bzl", isSource: isHTML, sniff: func(page []byte) bool { return !hasTemplateTag(page) }, sniffAll: true},
	{kind: "html_template_library", target: "html_template_files", defs: "core:defs.bzl", isSource: isHTMLTemplate, isCertain: func(name string) bool { return !isHTML(name) }, sniff: hasTemplateTag, sniffAll: true},
	{kind: "powershell_source_library", target: "powershell_files", defs: "powershell:defs.bzl", isSource: isLeftover("powershell"), depsByHand: true},
	{kind: "swift_source_library", target: "swift_files", defs: "swift:defs.bzl", isSource: func(name string) bool { return path.Ext(name) == ".swift" }},
	{kind: "xml_library", target: "xml_files", defs: "core:defs.bzl", isSource: hasExtension("xml")},
	{kind: "yaml_library", target: "yaml_files", defs: "core:defs.bzl", isSource: isYAML, schemas: true},
}

var workspaceFiles = []string{"MODULE.bazel", "REPO.bazel", "WORKSPACE", "WORKSPACE.bazel"}

const moduleLockFile = "MODULE.bazel.lock"

type leftovers struct {
	args     language.GenerateArgs
	kinds    map[string]rule.KindInfo
	rep      common.Reporter
	families []family
	ignored  *common.IgnoredDirs
	locks    map[string]bool
	heads    *headCache
	lost     func(*rule.Rule) bool
	moved    map[string]bool

	bound           map[string]bool
	ownLibrary      map[string]string
	configLibraries map[string]bool

	targets map[string]string
	walked  func() []string
}

func newLeftovers(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) *leftovers {
	l := &leftovers{args: args, kinds: kinds, rep: rep, families: leftoverFamilies, heads: newHeadCache(args, rep), lost: common.LostProgram(args, kinds), moved: make(map[string]bool)}
	l.ignored = common.Cached(args.Config, "bazelignored", "", func() *common.IgnoredDirs {
		return common.BazelIgnored(args.Config, languageName, rep.Fail)
	})
	l.locks = common.ModuleLocks(args.Config)
	l.bindConfigs()
	l.targets = programTargets(args, kinds)
	l.walked = sync.OnceValue(l.files)
	return l
}

func (l *leftovers) bindConfigs() {
	l.bound, l.ownLibrary, l.configLibraries = map[string]bool{}, map[string]string{}, map[string]bool{}
	if l.args.File != nil {
		entries := common.NewEntries(l.args, l.kinds)
		for _, r := range l.args.File.Rules {
			if slices.ContainsFunc(leftoverFamilies, func(f family) bool { return f.kind == r.Kind() }) && common.IsConfigLibrary(r) && entries.Unedited(r) {
				l.configLibraries[r.Name()] = true
			}
		}
	}
	shared := l.families
	for _, config := range common.BoundConfigs(l.args) {
		l.bound[config.File] = true
		if l.ownLibrary[config.File] != "" || !slices.Contains(sourceExtensions.ListsFindings, config.Tool) {
			continue
		}
		for _, f := range shared {
			if f.isSource(path.Base(config.File)) {
				f.target, f.config = common.ConfigLibraryName(config.Name), config.Name
				l.ownLibrary[config.File] = f.target
				l.families = append(slices.Clone(l.families), f)
				break
			}
		}
	}
}

func (l *leftovers) takes(f family, name string) bool {
	if target := l.ownLibrary[name]; target != "" {
		return f.target == target
	}
	return f.config == ""
}

func (l *leftovers) rules(entries *common.Entries) ([]*rule.Rule, []common.Claimant) {
	if l.args.File == nil && len(l.args.OtherGen) == 0 && !common.PackagesOfModuleFiles(l.args.Config)[l.args.Rel] {
		return nil, nil
	}
	held := common.HeldFiles(l.args, func(kind, name string) bool {
		lists := func(f family) bool { return f.kind == kind && f.target == name }
		return l.configLibraries[name] || l.isGeneratedProgram(common.ExistingRule(l.args.File, kind, name)) || slices.ContainsFunc(leftoverFamilies, lists) || slices.ContainsFunc(l.families, lists)
	})
	owners := common.FileOwners(l.args, l.kinds)
	free := slices.DeleteFunc(l.files(), func(name string) bool {
		return held[name] && !sharedWithChart(l.args, name) || owners.TakenByDefault(name) || l.leftOut(name) || l.linked(name)
	})
	generated := make(map[string]*rule.Rule)
	var claimants []common.Claimant
	var programs []*rule.Rule
	for _, f := range l.families {
		var srcs, open []string
		for _, name := range free {
			switch {
			case !l.takes(f, name) || f.leavesOut != nil && f.leavesOut(l.args.Config, path.Dir(path.Join(l.args.Rel, name))) || !f.matches(name, l.heads):
			case f.besideUpstream && owners.OnlyUpstreamBeside(name, f.kind, f.target):
				srcs = append(srcs, name)
			default:
				open = append(open, name)
			}
		}
		placeable := common.Placeable(l.args, l.kinds, open)
		if f.kind == shellFamily.kind && f.config == "" {
			programs, claimants, placeable = l.splitShell(entries, claimants, placeable)
		}
		srcs = append(srcs, placeable...)
		if build := l.buildFile(); f.kind == starlarkKind && f.isSource(build) && !held[build] && !l.leftOut(build) && !l.linked(build) && !slices.Contains(srcs, build) {
			srcs = append(srcs, build)
		}
		var schemas *groupPlan
		if f.schemas {
			schemas, srcs = l.planSchemas(f, entries, srcs)
		}
		r := f.rule(entries, srcs, l.couldWrite)
		if r == nil {
			continue
		}
		if f.schemas {
			common.WhenResolved(r, func(c *config.Config) { schemas.resolve(c, r) })
		}
		if pageTargets[f.kind] != "" && f.config == "" {
			l.planLinks(r, srcs)
		}
		generated[f.target] = r
		for _, claimant := range f.claims(l.args.Rel, srcs) {
			claimant.Sole = true
			claimant.Yield = func() { delete(generated, f.target) }
			claimants = append(claimants, claimant)
		}
	}
	claimants = common.YieldClaims(l.args, languageName, claimants)
	var out []*rule.Rule
	for _, f := range l.families {
		if r := generated[f.target]; r != nil {
			out = append(out, r)
		}
	}
	return append(out, programs...), claimants
}

func (l *leftovers) buildFile() string {
	if l.args.File != nil {
		return filepath.Base(l.args.File.Path)
	}
	return l.args.Config.ValidBuildFileNames[0]
}

func (l *leftovers) files() []string {
	files := slices.DeleteFunc(slices.Clone(l.args.RegularFiles), func(name string) bool { return strings.Contains(name, "/") })
	err := common.WalkDir(l.args.Config, l.args.Rel, func(rel string, d fs.DirEntry, err error) error {
		name := strings.TrimPrefix(strings.TrimPrefix(rel, l.args.Rel), "/")
		switch {
		case err != nil:
			common.NoteSkipped(languageName, rel, err)
		case d.IsDir() && name != "" && (l.closed(rel) || l.packaged(name) || l.excluded(name) || common.GitIgnored(l.args.Config, rel, true, languageName, l.rep.Fail)):
			return fs.SkipDir
		case d.Type().IsRegular() && strings.Contains(name, "/"):
			files = append(files, name)
		}
		return nil
	})
	if err != nil {
		common.NoteSkipped(languageName, l.args.Rel, err)
	}
	for _, name := range slices.Sorted(maps.Keys(l.bound)) {
		if strings.Contains(name, "/") && !slices.Contains(files, name) && common.IsFile(l.args.Config, path.Join(l.args.Rel, name)) && !l.excludedAnywhere(name) && !l.anyFolder(name, func(folder string) bool {
			return l.packaged(folder) || l.linked(folder)
		}) {
			files = append(files, name)
		}
	}
	return files
}

func (l *leftovers) closed(rel string) bool {
	base := path.Base(rel)
	return strings.HasPrefix(base, ".") && base != ".github" || l.foreign(rel)
}

func (l *leftovers) foreign(rel string) bool {
	return path.Base(rel) == "node_modules" || l.ignored.Has(rel) ||
		slices.ContainsFunc(workspaceFiles, func(name string) bool { return common.Exists(l.args.Config, path.Join(rel, name)) })
}

func (l *leftovers) anyFolder(name string, match func(folder string) bool) bool {
	for folder := path.Dir(name); folder != "."; folder = path.Dir(folder) {
		if match(folder) {
			return true
		}
	}
	return false
}

func (l *leftovers) packaged(folder string) bool {
	return common.IsPackage(l.args.Config, path.Join(l.args.Rel, folder))
}

func (l *leftovers) excluded(name string) bool {
	return common.Excluded(l.args.Config, path.Join(l.args.Rel, name))
}

func (l *leftovers) excludedAnywhere(name string) bool {
	return l.excluded(name) || l.anyFolder(name, l.excluded)
}

func (l *leftovers) leftOut(name string) bool {
	rel := path.Join(l.args.Rel, name)
	return common.LeftAlone(rel) || common.IsLockFile(path.Base(name)) || l.locks[rel] || l.excluded(name) ||
		common.GitIgnored(l.args.Config, rel, false, languageName, l.rep.Fail)
}

func (l *leftovers) linked(name string) bool {
	info, err := os.Lstat(filepath.Join(l.args.Dir, filepath.FromSlash(name)))
	return err == nil && info.Mode()&fs.ModeSymlink != 0
}

func (l *leftovers) couldWrite(f family, entry string) bool {
	name, local := common.LocalSource(l.args.Rel, entry)
	if !local || !f.isSource(path.Base(name)) {
		return false
	}
	if l.excludedAnywhere(name) {
		return true
	}
	return !l.leftOut(name) && !l.linked(name) && !l.anyFolder(name, func(folder string) bool {
		return !l.bound[name] && l.closed(path.Join(l.args.Rel, folder)) || l.linked(folder)
	})
}

func (l *leftovers) dropped(f family, entry string) bool {
	name, _ := common.LocalSource(l.args.Rel, entry)
	return l.couldWrite(f, entry) && (l.excludedAnywhere(name) || l.anyFolder(name, l.packaged))
}
