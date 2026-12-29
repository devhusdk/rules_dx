package php

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	bootstrapAttr     = "bootstrap"
	configAttr        = "config"
	configKind        = "filegroup"
	phpunitConfigName = "phpunit_config"
)

type phpunitConfig struct {
	bootstrap string
	err       error
}

func phpunitConfigOf(c *config.Config, rel string) (string, bool) {
	return nearestConfig(rel, func(file string) bool { return common.IsFile(c, file) })
}

func nearestConfig(rel string, usable func(file string) bool) (string, bool) {
	for dir := range common.Ancestors(rel) {
		for _, name := range common.PHPUnitConfigs {
			if file := path.Join(dir, name); usable(file) {
				return file, true
			}
		}
	}
	return "", false
}

func shared(c *config.Config, rep common.Reporter) func(file string) bool {
	return func(file string) bool {
		return common.IsFile(c, file) && !common.Excluded(c, file) && !common.GitIgnored(c, file, false, languageName, rep.Fail) && !common.OwnedByAncestor(c, path.Dir(file), treeDirs...)
	}
}

func configValue(args language.GenerateArgs, rep common.Reporter) string {
	file, found := nearestConfig(args.Rel, shared(args.Config, rep))
	if !found {
		return ""
	}
	dir, name := path.Split(file)
	if dir = strings.TrimSuffix(dir, "/"); dir == args.Rel {
		return name
	}
	return label.New("", dir, phpunitConfigName).String()
}

func dropStaleConfig(args language.GenerateArgs, existing *rule.Rule, want string) {
	value := existing.AttrString(configAttr)
	if value == "" || value == want || existing.ShouldKeep() || rule.ShouldKeep(existing.Attr(configAttr)) {
		return
	}
	gone := slices.Contains(common.PHPUnitConfigs, value) && !common.IsFile(args.Config, path.Join(args.Rel, value))
	if gone || strings.HasSuffix(value, ":"+phpunitConfigName) {
		existing.DelAttr(configAttr)
	}
}

func dropGoneBootstrap(args language.GenerateArgs, existing *rule.Rule, configured string) {
	written := existing.AttrString(bootstrapAttr)
	if written == "" || existing.ShouldKeep() || rule.ShouldKeep(existing.Attr(bootstrapAttr)) {
		return
	}
	value, err := label.Parse(written)
	if err != nil || value.Repo != "" {
		return
	}
	file := path.Join(value.Abs("", args.Rel).Pkg, value.Name)
	if file == configured && !common.IsFile(args.Config, file) && !common.RuleOutputs(args.File.Rules...)[value.Name] {
		existing.DelAttr(bootstrapAttr)
	}
}

func planConfig(args language.GenerateArgs, result *language.GenerateResult, rep common.Reporter) {
	var existing *rule.Rule
	if args.File != nil {
		if i := slices.IndexFunc(args.File.Rules, func(r *rule.Rule) bool { return r.Name() == phpunitConfigName }); i >= 0 {
			existing = args.File.Rules[i]
		}
	}
	if existing != nil && (existing.Kind() != configKind || existing.ShouldKeep()) {
		return
	}
	usable := shared(args.Config, rep)
	i := slices.IndexFunc(common.PHPUnitConfigs, func(name string) bool { return usable(path.Join(args.Rel, name)) })
	if i < 0 {
		if existing != nil {
			result.Empty = append(result.Empty, rule.NewRule(configKind, phpunitConfigName))
		}
		return
	}
	srcs := []string{common.PHPUnitConfigs[i]}
	if existing != nil {
		existing.SetAttr("srcs", srcs)
	}
	files := rule.NewRule(configKind, phpunitConfigName)
	files.SetAttr("srcs", srcs)
	files.SetAttr("visibility", []string{"//" + args.Rel + ":__subpackages__"})
	result.Gen = append(result.Gen, files)
	result.Imports = append(result.Imports, nil)
}

func readBootstrap(c *config.Config, rel string) (string, error) {
	file, found := phpunitConfigOf(c, rel)
	if !found {
		return "", nil
	}
	read := common.Cached(c, "php_phpunit_config", file, func() phpunitConfig {
		var manifest struct {
			Bootstrap string `xml:"bootstrap,attr"`
		}
		err := common.ReadManifest(c.RepoRoot, file, func(content []byte) error {
			return common.NewXMLDecoder(content).Decode(&manifest)
		})
		return phpunitConfig{bootstrap: manifest.Bootstrap, err: err}
	})
	if read.err != nil || read.bootstrap == "" || path.IsAbs(read.bootstrap) {
		return "", read.err
	}
	return path.Join(path.Dir(file), read.bootstrap), nil
}

func bootstrapFile(c *config.Config, rel string) string {
	file, err := readBootstrap(c, rel)
	if err != nil {
		return ""
	}
	return file
}

func bootstrapSpec(file string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "bootstrap //" + file}
}

func planTest(args language.GenerateArgs, src, name string, rep common.Reporter) (common.PlannedRule, error) {
	planned, err := common.PlanTest(TestKind, src, func(string) (string, error) { return name, nil }, parseTestImports)
	if err != nil {
		return planned, err
	}
	existing := common.ExistingRule(args.File, TestKind, planned.Rule.Name())
	want := configValue(args, rep)
	if want != "" {
		planned.Rule.SetAttr(configAttr, want)
	}
	if existing != nil {
		dropStaleConfig(args, existing, want)
	}
	if _, configured := phpunitConfigOf(args.Config, args.Rel); configured {
		var file string
		file, err = readBootstrap(args.Config, args.Rel)
		if existing != nil && file != "" {
			dropGoneBootstrap(args, existing, file)
		}
		return planned, err
	}
	if existing != nil && existing.Attr(bootstrapAttr) != nil {
		planned.Rule.SetAttr(bootstrapAttr, existing.Attr(bootstrapAttr))
	}
	return planned, nil
}

func resolveBootstrap(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) []string {
	file := bootstrapFile(c, from.Pkg)
	if file == "" {
		return nil
	}
	spec := bootstrapSpec(file)
	owners := ix.FindRulesByImportWithConfig(c, spec, languageName)
	if len(owners) == 0 {
		return nil
	}
	pkg := owners[0].Label.Pkg
	name := strings.TrimPrefix(strings.TrimPrefix(file, pkg), "/")
	if pkg == from.Pkg {
		r.SetAttr(bootstrapAttr, name)
	} else {
		r.SetAttr(bootstrapAttr, label.New("", pkg, name).String())
	}
	return []string{spec.Imp}
}
