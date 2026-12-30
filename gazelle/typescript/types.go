package typescript

import (
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	typesKind        = "javascript_framework_types"
	typesName        = "framework_types"
	typesSourcesKind = "javascript_types_sources"
	typesSourcesName = "types_srcs"
	globalsName      = "global_types"
)

var typesKinds = map[string]rule.KindInfo{
	typesKind: {
		NonEmptyAttrs:  map[string]bool{"data": true},
		MergeableAttrs: map[string]bool{"data": true, "framework": true, "node_modules": true, "packages": true},
	},
	typesSourcesKind: {
		NonEmptyAttrs:  map[string]bool{"data": true},
		MergeableAttrs: map[string]bool{"data": true},
	},
}

var typesConfigExts = []string{".js", ".mjs", ".cjs", ".ts", ".mts", ".cts", ".json"}

func generateTypes(args language.GenerateArgs, project common.TypesProject, inProject bool, result *language.GenerateResult, rep common.Reporter) error {
	root := inProject && project.Dir == args.Rel
	owner, shared := "", false
	bundle, inBundle := common.BundleDir(args.Config, args.Rel)
	switch {
	case inProject && !root && project.Covers(args.Rel):
		owner, shared = project.Dir, true
	case inBundle && bundle != args.Rel:
		owner, shared = bundle, true
	}
	if root {
		if err := generateTypesProject(args, project, result, rep); err != nil {
			return err
		}
	}
	if shared {
		files, err := packageFiles(args.Config, args.Rel, rep)
		if err != nil {
			return err
		}
		if len(files) > 0 {
			r := rule.NewRule(typesSourcesKind, typesSourcesName)
			r.SetAttr("data", files)
			r.SetAttr("visibility", []string{"//" + owner + ":__pkg__"})
			common.MarkFixtureTestonly(args, r)
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
		}
	}
	if inBundle && bundle == args.Rel {
		if err := generateBundleSources(args, result, rep); err != nil {
			return err
		}
	}
	dropStaleTypes(args, result)
	return nil
}

func generateTypesProject(args language.GenerateArgs, project common.TypesProject, result *language.GenerateResult, rep common.Reporter) error {
	c := args.Config
	framework, ok := common.NpmLabelFor(c, args.Rel, project.Step.Package)
	if !ok {
		return nil
	}
	files, err := common.TypesFiles(c, args.Rel, rep.Fail)
	if err != nil {
		return err
	}
	data := slices.DeleteFunc(files, func(name string) bool {
		return !slices.Contains(typesConfigExts, path.Ext(name)) || project.Writes(args.Rel, name)
	})
	dirs, err := project.SourceDirs(c, rep.Fail)
	if err != nil {
		return err
	}
	sources, err := sourceLabels(args, dirs, rep)
	if err != nil {
		return err
	}
	data = append(data, sources...)
	declared, err := common.DeclaredNpmPackages(c, args.Rel)
	if err != nil {
		return err
	}
	packages := slices.DeleteFunc(declared, func(name string) bool {
		if name == project.Step.Package || strings.HasPrefix(name, "@types/") && !project.Step.TypesPackages {
			return true
		}
		l, found := common.NpmLabelFor(c, args.Rel, name)
		return !found || l.Pkg != framework.Pkg
	})
	types := rule.NewRule(typesKind, typesName)
	types.SetAttr("data", data)
	types.SetAttr("framework", project.Step.Package)
	types.SetAttr("node_modules", "//"+framework.Pkg+":node_modules")
	if len(packages) > 0 {
		types.SetAttr("packages", packages)
	}

	deps, err := common.TSConfigDepsOf(c, args.Rel, project.Config)
	if err != nil {
		return err
	}
	for _, name := range append([]string{project.Step.Package, "@types/node"}, project.Step.TSConfigPackages...) {
		if l, found := common.NpmLabelFor(c, args.Rel, name); found {
			if dep := l.Rel(c.RepoName, args.Rel).String(); !slices.Contains(deps, dep) {
				deps = append(deps, dep)
			}
		}
	}
	cfg := rule.NewRule(configKind, configName)
	cfg.SetAttr("src", project.Config)
	cfg.SetAttr("deps", deps)
	cfg.SetAttr("generated_types", ":"+typesName)
	names := common.AmbientTSTypes(c)
	if len(names) == 0 {
		names = common.TSTypeNames(c)
	}
	if len(names) > 0 {
		cfg.SetAttr("types", names)
	}
	cfg.SetAttr("visibility", []string{"//visibility:public"})
	common.MarkFixtureTestonly(args, types, cfg)
	result.Gen = append(result.Gen, types, cfg)
	result.Imports = append(result.Imports, common.WrapRefImportSet(nil), common.WrapRefImportSet(nil))
	for _, scope := range slices.Sorted(maps.Keys(project.Step.Scopes)) {
		if !project.HasScope(c, scope) {
			continue
		}
		scoped := rule.NewRule(configKind, common.ScopeConfigName(scope))
		scoped.SetAttr("src", typesName+"."+scope+".tsconfig.json")
		scoped.SetAttr("deps", deps)
		scoped.SetAttr("generated_types", ":"+typesName+"_"+scope)
		if len(names) > 0 {
			scoped.SetAttr("types", names)
		}
		scoped.SetAttr("visibility", []string{"//visibility:public"})
		common.MarkFixtureTestonly(args, scoped)
		result.Gen = append(result.Gen, scoped)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	return nil
}

func generateBundleSources(args language.GenerateArgs, result *language.GenerateResult, rep common.Reporter) error {
	dirs, err := common.SourceDirsBelow(args.Config, args.Rel, rep.Fail)
	if err != nil {
		return err
	}
	data, err := sourceLabels(args, dirs, rep)
	if err != nil || len(data) == 0 {
		return err
	}
	r := rule.NewRule(typesSourcesKind, common.BundleSourcesName)
	r.SetAttr("data", data)
	common.MarkFixtureTestonly(args, r)
	result.Gen = append(result.Gen, r)
	result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	return nil
}

func sourceLabels(args language.GenerateArgs, dirs []string, rep common.Reporter) ([]string, error) {
	var labels []string
	for _, dir := range dirs {
		pkg := packageOf(args.Config, dir, args.Rel)
		if pkg != args.Rel {
			if label := "//" + pkg + ":" + typesSourcesName; !slices.Contains(labels, label) {
				labels = append(labels, label)
			}
			continue
		}
		files, err := common.TypesFiles(args.Config, dir, rep.Fail)
		if err != nil {
			return nil, err
		}
		for _, name := range files {
			labels = append(labels, strings.TrimPrefix(path.Join(dir, name), args.Rel+"/"))
		}
	}
	return labels, nil
}

func packageOf(c *config.Config, dir, top string) string {
	for dir != top {
		if common.HasBuildFile(c, dir) {
			return dir
		}
		if _, owned := common.AncestorOwner(c, dir); !owned && !common.MergedFolder(c, dir) {
			return dir
		}
		if dir = path.Dir(dir); dir == "." {
			dir = ""
		}
	}
	return dir
}

func packageFiles(c *config.Config, rel string, rep common.Reporter) ([]string, error) {
	files, err := common.TypesFiles(c, rel, rep.Fail)
	if err != nil {
		return nil, err
	}
	below, err := common.SourceDirsBelow(c, rel, rep.Fail)
	if err != nil {
		return nil, err
	}
	for _, dir := range below {
		if packageOf(c, dir, rel) != rel {
			continue
		}
		held, heldErr := common.TypesFiles(c, dir, rep.Fail)
		if heldErr != nil {
			return nil, heldErr
		}
		for _, name := range held {
			files = append(files, strings.TrimPrefix(path.Join(dir, name), rel+"/"))
		}
	}
	return files, nil
}

func dropStaleTypes(args language.GenerateArgs, result *language.GenerateResult) {
	if args.File == nil {
		return
	}
	for _, r := range args.File.Rules {
		ours := r.Kind() == typesKind && r.Name() == typesName ||
			r.Kind() == typesSourcesKind && (r.Name() == typesSourcesName || r.Name() == globalsName || r.Name() == common.BundleSourcesName) ||
			r.Kind() == configKind && r.Name() == configName && r.Attr("generated_types") != nil && !common.IsFile(args.Config, path.Join(args.Rel, tsconfigFile)) ||
			r.Kind() == configKind && strings.HasPrefix(r.AttrString("generated_types"), ":"+typesName+"_")
		if ours && common.ExistingRule(&rule.File{Rules: result.Gen}, r.Kind(), r.Name()) == nil {
			result.Empty = append(result.Empty, rule.NewRule(r.Kind(), r.Name()))
		}
	}
}
