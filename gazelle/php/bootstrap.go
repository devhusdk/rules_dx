package php

import (
	"encoding/xml"
	"path"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const bootstrapAttr = "bootstrap"

var phpunitConfigs = []string{"phpunit.xml", "phpunit.dist.xml", "phpunit.xml.dist"}

type phpunitConfig struct {
	bootstrap string
	err       error
}

func phpunitConfigOf(c *config.Config, rel string) (string, bool) {
	for dir := range common.Ancestors(rel) {
		for _, name := range phpunitConfigs {
			if file := path.Join(dir, name); common.IsFile(c, file) {
				return file, true
			}
		}
	}
	return "", false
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
			return xml.Unmarshal(content, &manifest)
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

func planTest(args language.GenerateArgs, src, name string) (common.PlannedRule, error) {
	planned, err := common.PlanTest(TestKind, src, func(string) (string, error) { return name, nil }, parseTestImports)
	if err != nil {
		return planned, err
	}
	if _, configured := phpunitConfigOf(args.Config, args.Rel); configured {
		_, err = readBootstrap(args.Config, args.Rel)
		return planned, err
	}
	if existing := common.ExistingRule(args.File, TestKind, planned.Rule.Name()); existing != nil && existing.Attr(bootstrapAttr) != nil {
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
