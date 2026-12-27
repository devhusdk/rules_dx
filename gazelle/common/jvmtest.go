package common

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	junitKey      = "_dx_junit"
	junit4        = "org.junit.runner"
	junitJupiter  = "org.junit.jupiter.api"
	junitPlatform = "junit_platform"
	kotlinTest    = "kotlin.test"
	junitDepsAttr = "runtime_deps"
)

var junitPlatformPackages = []string{"org.junit.jupiter.engine", "org.junit.platform.launcher.core"}

func junitOf(src ParsedSource) string {
	switch {
	case slices.Contains(src.Imports, "org.junit.*"), slices.ContainsFunc([]string{"org.junit.Test", junit4, "junit.framework"}, src.uses):
		return junit4
	case src.uses("org.junit.jupiter"):
		return junitJupiter
	case src.uses(kotlinTest):
		return kotlinTest
	}
	return ""
}

func hasMavenPackage(c *config.Config, name string) bool {
	labels, _ := ExternalLabels(c, "maven", name)
	return len(labels) > 0
}

func junitPlatformLabels(c *config.Config) []string {
	var out []string
	for _, name := range junitPlatformPackages {
		labels, _ := ExternalLabels(c, "maven", name)
		if len(labels) == 0 {
			return nil
		}
		out = append(out, labels[0].String())
	}
	return UnionStrings(out, nil)
}

func setJVMRunner(args language.GenerateArgs, r *rule.Rule) {
	old := rule.NewRule(r.Kind(), r.Name())
	if args.File != nil {
		if i := slices.IndexFunc(args.File.Rules, func(old *rule.Rule) bool { return old.Kind() == r.Kind() && old.Name() == r.Name() }); i >= 0 {
			old = args.File.Rules[i]
		}
	}
	if old.Attr("main_class") != nil || old.Attr("use_testrunner") != nil {
		return
	}
	labels := junitPlatformLabels(args.Config)
	junit := As[string](r.PrivateAttr(junitKey))
	if junit == kotlinTest {
		junit = ""
		if hasMavenPackage(args.Config, kotlinTestJupiter) {
			junit = junitJupiter
		}
	}
	switch {
	case len(labels) > 0 && (junit == junitJupiter || junit == "" && !hasMavenPackage(args.Config, junit4)):
		r.SetAttr(runnerAttr, junitPlatform)
	case old.Attr(runnerAttr) != nil:
		r.SetAttr(runnerAttr, old.Attr(runnerAttr))
	}
	if r.AttrString(runnerAttr) != junitPlatform || len(labels) == 0 {
		return
	}
	if old.Attr(junitDepsAttr) == nil {
		r.SetAttr(junitDepsAttr, labels)
		return
	}
	list, literal := old.Attr(junitDepsAttr).(*build.ListExpr)
	if !literal {
		return
	}
	for _, label := range labels {
		if !slices.ContainsFunc(list.List, func(item build.Expr) bool { return SameExpr(item, rule.ExprFromValue(label)) }) {
			list.List = append(list.List, rule.ExprFromValue(label))
			old.SetAttr(junitDepsAttr, list)
		}
	}
}
