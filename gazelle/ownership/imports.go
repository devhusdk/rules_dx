package ownership

import (
	"path"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

const (
	javascriptLibraryKind = "javascript_library"
	typescriptLibraryKind = "typescript_library"
)

var (
	runtimeDataKinds = []string{"javascript_binary", "javascript_test"}
	scriptKinds      = append([]string{javascriptLibraryKind, typescriptLibraryKind, "typescript_binary", "typescript_test", "astro_library", "svelte_library", "vue_library"}, runtimeDataKinds...)
)

func (l *leftovers) planImports(r *rule.Rule) {
	if l.runsLibrary(r) {
		return
	}
	scripts := slices.Concat(common.LocalSources(l.args.File, r, "srcs"), common.LocalSources(l.args.File, r, "main"))
	var snapshots []string
	if common.IsVitest(r) {
		for _, script := range scripts {
			if snapshot := common.VitestSnapshot(path.Join(l.args.Rel, script)); common.IsFile(l.args.Config, snapshot) && l.groupable(snapshot) {
				snapshots = append(snapshots, snapshot)
			}
		}
	}
	plan := l.planNamed(importedFiles, r, scripts, snapshots...)
	if slices.Contains(runtimeDataKinds, r.Kind()) {
		common.PlanRuntimeFiles(r, func(c *config.Config) ([]string, func(label.Label) bool) {
			files, _ := plan.labels(c)
			return files, func(dep label.Label) bool { return plan.staleGroup(dep) || plan.outsidePackage(c, dep) }
		})
		return
	}
	common.WhenResolved(r, func(c *config.Config) { plan.resolve(c, r) })
}

func (l *leftovers) runsLibrary(r *rule.Rule) bool {
	if r.Attr("library") != nil {
		return true
	}
	mains, data := common.LocalSources(l.args.File, r, "main"), common.LocalSources(l.args.File, r, "data")
	return len(mains) > 0 && slices.ContainsFunc(l.args.OtherGen, func(library *rule.Rule) bool {
		return library.Kind() == javascriptLibraryKind && slices.Contains(data, library.Name()) && slices.Contains(common.LocalSources(l.args.File, library, "srcs"), mains[0])
	})
}

func (l *leftovers) importsOf(script string) namedFiles {
	if !common.ImportsFiles(path.Base(script)) {
		return namedFiles{complete: true}
	}
	c := l.args.Config
	return common.Cached(c, "imports of", script, func() namedFiles {
		paths, err := common.NearestTSPaths(c, path.Dir(script))
		if err != nil {
			common.NoteSkipped(languageName, "imported files", err)
			return namedFiles{}
		}
		files, err := common.ImportedFiles(c, paths, script)
		if err != nil {
			common.NoteSkipped(languageName, script, err)
			return namedFiles{}
		}
		return namedFiles{slices.DeleteFunc(files, func(file string) bool { return !l.groupable(file) || inScriptLibrary(c, file) }), true}
	})
}

func inScriptLibrary(c *config.Config, file string) bool {
	pkg, _ := packageHolding(c, file)
	build := common.BuildFile(c, pkg)
	return build != nil && slices.ContainsFunc(build.Rules, func(r *rule.Rule) bool {
		return (r.Kind() == javascriptLibraryKind || r.Kind() == typescriptLibraryKind) && slices.Contains(common.LocalSources(build, r, "srcs"), nameIn(pkg, file))
	})
}
