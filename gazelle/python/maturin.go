package python

import (
	"cmp"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/pelletier/go-toml/v2"
)

const (
	extensionKind = "python_extension"
	maturinExt    = "python_maturin"
)

type maturinTarget struct {
	project string
	library string
}

type maturinModule struct {
	project string
	dir     string
	name    string
}

type maturinSettings struct {
	ModuleName   string `toml:"module-name"`
	PythonSource string `toml:"python-source"`
	ManifestPath string `toml:"manifest-path"`
}

type cargoLibrary struct {
	Package struct {
		Name string `toml:"name"`
	} `toml:"package"`
	Lib struct {
		Name      string   `toml:"name"`
		CrateType []string `toml:"crate-type"`
	} `toml:"lib"`
}

func configureMaturin(c *config.Config, rel string, project pyproject, rep common.Reporter) {
	settings := project.Tool.Maturin
	manifest := path.Join(rel, "Cargo.toml")
	if project.BuildSystem.Backend != "maturin" || settings.ManifestPath != "" || !common.IsFile(c, manifest) {
		return
	}
	var cargo cargoLibrary
	content, err := common.ReadSource(filepath.Join(c.RepoRoot, manifest))
	if err == nil {
		err = toml.Unmarshal(content, &cargo)
	}
	if err != nil {
		rep.Fail(common.InPackage(rel), "python: %s: read the maturin crate: %v", manifest, err)
		return
	}
	if !slices.Contains(cargo.Lib.CrateType, "cdylib") {
		return
	}
	module := settings.ModuleName
	if module == "" {
		module = cargo.Lib.Name
		if module == "" {
			module = strings.ReplaceAll(cargo.Package.Name, "-", "_")
		}
	}
	parts := strings.Split(module, ".")
	if len(parts) == 1 {
		parts = append(parts, parts[0])
	}
	c.Exts[maturinExt] = &maturinModule{
		project: rel,
		dir:     path.Join(append([]string{rel, settings.PythonSource}, parts[:len(parts)-1]...)...),
		name:    parts[len(parts)-1],
	}
}

func maturinAt(c *config.Config, rel string) *maturinModule {
	if module := common.As[*maturinModule](c.Exts[maturinExt]); module != nil && module.dir == rel {
		return module
	}
	return nil
}

func maturinRule(args language.GenerateArgs, pkgDotted string, generated []*rule.Rule) (*rule.Rule, []common.ImportRef, error) {
	module := maturinAt(args.Config, args.Rel)
	if module == nil {
		return nil, nil, nil
	}
	target := maturinTarget{project: module.project}
	name := extensionName(args.File, module.name, generated)
	if existing := common.ExistingRule(args.File, extensionKind, name); existing != nil {
		if existing.Attr("srcs") != nil {
			return nil, nil, nil
		}
		target.library = existing.AttrString("library")
	}
	r := rule.NewRule(extensionKind, name)
	if name != module.name {
		r.SetAttr("module_name", module.name)
	}
	r.SetPrivateAttr(maturinExt, target)
	if common.ShouldSetVisibility(args) {
		r.SetAttr("visibility", []string{"//visibility:public"})
	}
	stub := module.name + ".pyi"
	if !slices.Contains(args.RegularFiles, stub) {
		return r, nil, nil
	}
	r.SetAttr("pyi_srcs", []string{stub})
	content, err := common.ReadSource(filepath.Join(args.Dir, stub))
	if err != nil {
		return nil, nil, err
	}
	refs, err := importRefs(ParseModule(content).Imports, packageOf(stub, pkgDotted))
	return r, refs, err
}

func extensionName(f *rule.File, module string, generated []*rule.Rule) string {
	if common.ExistingRule(f, extensionKind, module) != nil {
		return module
	}
	taken := func(r *rule.Rule) bool { return r.Name() == module && r.Kind() != extensionKind }
	if slices.ContainsFunc(generated, taken) || f != nil && slices.ContainsFunc(f.Rules, taken) {
		return module + "_extension"
	}
	return module
}

func extensionModule(r *rule.Rule) string {
	parts := strings.Split(cmp.Or(r.AttrString("module_name"), r.Name()), ".")
	return parts[len(parts)-1]
}

func maturinCrate(pkg string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: common.RustLanguage, Imp: common.SharedLibrarySpec(pkg)}
}

func resolveMaturin(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) {
	target, ok := r.PrivateAttr(maturinExt).(maturinTarget)
	if !ok {
		return
	}
	if found := ix.FindRulesByImportWithConfig(c, maturinCrate(target.project), common.RustLanguage); len(found) == 1 {
		target.library = found[0].Label.Rel(from.Repo, from.Pkg).String()
	}
	if target.library != "" {
		r.SetAttr("library", target.library)
	}
}

func isBuiltExtension(args language.GenerateArgs) func(string) bool {
	var modules []string
	if module := maturinAt(args.Config, args.Rel); module != nil {
		modules = append(modules, module.name)
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if r.Kind() == extensionKind {
				modules = append(modules, extensionModule(r))
			}
		}
	}
	return func(name string) bool {
		module, _, _ := strings.Cut(name, ".")
		return common.HasExt(name, []string{".so", ".pyd"}) && slices.Contains(modules, module)
	}
}
