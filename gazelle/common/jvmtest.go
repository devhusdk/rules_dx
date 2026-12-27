package common

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	junitKey      = "_dx_junit"
	junit4        = "org.junit.runner"
	junitJupiter  = "org.junit.jupiter.api"
	junitPlatform = "junit_platform"
)

var junitPlatformPackages = []string{"org.junit.jupiter.engine", "org.junit.platform.launcher.core"}

func junitOf(src ParsedSource) string {
	switch {
	case slices.Contains(src.Imports, "org.junit.*"), slices.ContainsFunc([]string{"org.junit.Test", junit4, "junit.framework"}, src.uses):
		return junit4
	case src.uses("org.junit.jupiter"):
		return junitJupiter
	}
	return ""
}

func hasMavenPackage(c *config.Config, name string) bool {
	labels, _ := ExternalLabels(c, "maven", name)
	return len(labels) > 0
}

func runsOnJUnitPlatform(c *config.Config, junit string) bool {
	if junit == junit4 || junit == "" && hasMavenPackage(c, junit4) {
		return false
	}
	return !slices.ContainsFunc(junitPlatformPackages, func(name string) bool { return !hasMavenPackage(c, name) })
}

func setJVMRunner(args language.GenerateArgs, r *rule.Rule, imports ImportSet) ImportSet {
	junit := As[string](r.PrivateAttr(junitKey))
	var old *rule.Rule
	if args.File != nil {
		if i := slices.IndexFunc(args.File.Rules, func(old *rule.Rule) bool { return old.Kind() == r.Kind() && old.Name() == r.Name() }); i >= 0 {
			old = args.File.Rules[i]
		}
	}
	switch {
	case old != nil && (old.Attr("main_class") != nil || old.Attr("use_testrunner") != nil):
		return imports
	case runsOnJUnitPlatform(args.Config, junit):
		r.SetAttr(runnerAttr, junitPlatform)
	case old != nil && old.Attr(runnerAttr) != nil:
		r.SetAttr(runnerAttr, old.Attr(runnerAttr))
	}
	if r.AttrString(runnerAttr) == junitPlatform {
		imports.Names = UnionStrings(imports.Names, junitPlatformPackages)
	}
	return imports
}
