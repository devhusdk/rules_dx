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
	allClassesKey = "_dx_all_test_classes"
	junit4        = "org.junit.runner"
	junitJupiter  = "org.junit.jupiter.api"
	junitPlatform = "junit_platform"
	kotlinTest    = "kotlin.test"
	junitDepsAttr = "runtime_deps"
	junitLauncher = "org.junit.platform.launcher.core"
	kotestRunner  = "io.kotest.runner.junit.platform"
	scalaTest     = "org.scalatest"
)

const Kotest = "io.kotest"

var (
	jupiterPackages = []string{"org.junit.jupiter.engine", junitLauncher}
	kotestPackages  = []string{kotestRunner, junitLauncher}
)

type junitUse struct {
	junit  string
	kotest bool
}

func junitUseOf(src ParsedSource) junitUse {
	junit := junitOf(src)
	return junitUse{junit: junit, kotest: src.uses(Kotest+".core.spec") || junit == "" && src.uses(Kotest)}
}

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

func junitPlatformLabels(c *config.Config, packages []string) []string {
	var out []string
	for _, name := range packages {
		labels, _ := ExternalLabels(c, "maven", name)
		if len(labels) == 0 {
			return nil
		}
		out = append(out, labels[0].String())
	}
	return UnionStrings(out, nil)
}

type SbtFramework struct {
	Import  string
	Package string
}

type jvmRunner struct {
	name     string
	selected bool
	deps     []string
}

const sbtRunnerName = "sbt"

func testRunner(c *config.Config, use junitUse) jvmRunner {
	runner := junitRunner(c, use.junit)
	if !use.kotest {
		return runner
	}
	labels := junitPlatformLabels(c, kotestPackages)
	if len(labels) == 0 {
		return runner
	}
	if use.junit != "" && runner.selected {
		labels = UnionStrings(labels, runner.deps)
	}
	return jvmRunner{name: junitPlatform, selected: true, deps: labels}
}

func junitRunner(c *config.Config, junit string) jvmRunner {
	labels := junitPlatformLabels(c, jupiterPackages)
	if junit == kotlinTest {
		junit = ""
		if hasMavenPackage(c, kotlinTestJupiter) {
			junit = junitJupiter
		}
	}
	return jvmRunner{
		name:     junitPlatform,
		selected: len(labels) > 0 && (junit == junitJupiter || junit == "" && !hasMavenPackage(c, junit4)),
		deps:     labels,
	}
}

func sbtRunner(c *config.Config, sources []ParsedSource, frameworks []SbtFramework) jvmRunner {
	uses := func(name string) bool {
		return slices.ContainsFunc(sources, func(src ParsedSource) bool { return src.uses(name) })
	}
	if uses(scalaTest) {
		return jvmRunner{}
	}
	used := slices.DeleteFunc(slices.Clone(frameworks), func(f SbtFramework) bool { return !uses(f.Import) })
	if len(used) == 0 && !hasMavenPackage(c, scalaTest) {
		used = frameworks
	}
	runner := jvmRunner{name: sbtRunnerName}
	for _, framework := range used {
		labels, _ := ExternalLabels(c, "maven", framework.Package)
		known, _ := ExternalLabels(c, "maven", framework.Import)
		runner.selected = runner.selected || len(labels) > 0
		for _, label := range labels {
			if !slices.Contains(known, label) {
				runner.deps = UnionStrings(runner.deps, []string{label.String()})
			}
		}
	}
	if !runner.selected && uses("org.junit.jupiter") {
		return junitRunner(c, junitJupiter)
	}
	return runner
}

func setJVMRunner(args language.GenerateArgs, r *rule.Rule, runner jvmRunner) {
	old := writtenRule(args, r)
	if old == nil {
		old = rule.NewRule(r.Kind(), r.Name())
	}
	if old.Attr("main_class") != nil || old.Attr("use_testrunner") != nil {
		return
	}
	if As[bool](r.PrivateAttr(allClassesKey)) {
		r.DelAttr(testClassAttr)
	}
	switch {
	case old.Attr(runnerAttr) != nil:
		r.SetAttr(runnerAttr, old.Attr(runnerAttr))
	case runner.selected:
		r.SetAttr(runnerAttr, runner.name)
	}
	if r.AttrString(runnerAttr) != runner.name || len(runner.deps) == 0 {
		return
	}
	if old.Attr(junitDepsAttr) == nil {
		r.SetAttr(junitDepsAttr, runner.deps)
		return
	}
	appendLabels(old, runner.deps)
}

func writtenRule(args language.GenerateArgs, r *rule.Rule) *rule.Rule {
	if args.File == nil {
		return nil
	}
	i := slices.IndexFunc(args.File.Rules, func(old *rule.Rule) bool { return old.Kind() == r.Kind() && old.Name() == r.Name() })
	if i < 0 {
		return nil
	}
	return args.File.Rules[i]
}

func appendLabels(old *rule.Rule, labels []string) {
	list, literal := old.Attr(runtimeDepsAttr).(*build.ListExpr)
	if !literal {
		return
	}
	for _, label := range labels {
		if !slices.ContainsFunc(list.List, func(item build.Expr) bool { return SameExpr(item, rule.ExprFromValue(label)) }) {
			list.List = append(list.List, rule.ExprFromValue(label))
			old.SetAttr(runtimeDepsAttr, list)
		}
	}
}
