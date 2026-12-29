package typescript

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

type globalTypes struct {
	labels []string
	deps   []string
}

type globalFiles struct {
	files []string
	specs []string
}

func globalDeclarations(c *config.Config, root, dir string, rep common.Reporter) (globalFiles, error) {
	var out globalFiles
	if _, inProject, err := common.NearestTypesProject(c, dir); err != nil || inProject {
		return out, err
	}
	files, err := common.TypesFiles(c, dir, rep.Fail)
	if err != nil {
		return out, err
	}
	modules := make(map[string]bool, len(files))
	for _, name := range files {
		if isSupported(name) && !IsDeclaration(name) {
			modules[ModuleName(name)] = true
		}
	}
	for _, name := range files {
		if !IsDeclaration(name) || modules[ModuleName(name)] {
			continue
		}
		covered, coversErr := common.TSConfigCovers(c, root, tsconfigFile, path.Join(dir, name))
		if coversErr != nil {
			return out, coversErr
		}
		if !covered {
			continue
		}
		src, readErr := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), name))
		if readErr != nil {
			return out, readErr
		}
		if !common.DeclaresGlobals(src) {
			continue
		}
		var specs []string
		resolved := true
		common.Scan(src, func(ref common.ImportRef) {
			specs = append(specs, ref.Spec)
			resolved = resolved && len(common.TypesLabelsFor(c, dir, ref.Spec)) > 0
		})
		if resolved {
			out.files = append(out.files, name)
			out.specs = append(out.specs, specs...)
		}
	}
	return out, nil
}

func generateGlobals(args language.GenerateArgs, result *language.GenerateResult, rep common.Reporter) ([]string, error) {
	root, found := common.NearestDir(args.Config, args.Rel, tsconfigFile)
	if !found || !slices.ContainsFunc(args.RegularFiles, IsDeclaration) {
		return nil, nil
	}
	globals, err := globalDeclarations(args.Config, root, args.Rel, rep)
	if err != nil || len(globals.files) == 0 {
		return nil, err
	}
	r := rule.NewRule(typesSourcesKind, globalsName)
	r.SetAttr("data", globals.files)
	r.SetAttr("visibility", []string{"//visibility:public"})
	common.MarkFixtureTestonly(args, r)
	result.Gen = append(result.Gen, r)
	result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	return globals.files, nil
}

func projectGlobals(c *config.Config, root string, rep common.Reporter) (globalTypes, error) {
	var out globalTypes
	var walk func(dir string) error
	walk = func(dir string) error {
		if dir != root {
			name := path.Base(dir)
			if strings.HasPrefix(name, ".") || name == "node_modules" || common.Excluded(c, dir) || common.GitIgnored(c, dir, true, "typescript", rep.Fail) || common.IsFile(c, path.Join(dir, tsconfigFile)) {
				return nil
			}
		}
		if _, owned := common.AncestorOwner(c, dir); !owned || common.HasBuildFile(c, dir) {
			globals, err := globalDeclarations(c, root, dir, rep)
			if err != nil {
				return err
			}
			if len(globals.files) > 0 {
				name := "//" + dir + ":" + globalsName
				if dir == root {
					name = ":" + globalsName
				}
				out.labels = append(out.labels, name)
			}
			for _, spec := range globals.specs {
				for _, l := range common.TypesLabelsFor(c, dir, spec) {
					if dep := l.Rel(c.RepoName, root).String(); !slices.Contains(out.deps, dep) {
						out.deps = append(out.deps, dep)
					}
				}
			}
		}
		for _, folder := range common.Folders(c, dir) {
			if err := walk(path.Join(dir, folder)); err != nil {
				return err
			}
		}
		return nil
	}
	err := walk(root)
	slices.Sort(out.labels)
	return out, err
}

func visibleTypesDeps(c *config.Config, rel string) ([]string, error) {
	var out []string
	for dir := range common.Ancestors(rel) {
		names, err := common.DeclaredNpmPackages(c, dir)
		if err != nil {
			return nil, err
		}
		for _, name := range names {
			if !strings.HasPrefix(name, "@types/") {
				continue
			}
			if l, found := common.NpmLabelFor(c, rel, name); found {
				out = append(out, l.Rel(c.RepoName, rel).String())
			}
		}
	}
	return out, nil
}
