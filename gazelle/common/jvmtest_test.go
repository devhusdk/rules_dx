package common

import (
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestJVMTestRunner(t *testing.T) {
	const kind = "java_test"
	const both = "org.junit.jupiter.engine org.junit.platform.launcher.core"
	for _, tc := range []struct {
		name, packages, imports, attr, value, want string
	}{
		{name: "Jupiter", packages: both + " org.junit.runner", imports: "org.junit.jupiter.api.Test", want: junitPlatform},
		{name: "Jupiter without its launcher", packages: "org.junit.jupiter.engine", imports: "org.junit.jupiter.api.Test"},
		{name: "JUnit 4", packages: both, imports: "org.junit.Test"},
		{name: "JUnit 4 through a wildcard", packages: both, imports: "org.junit.*"},
		{name: "JUnit 4 assertions in a Jupiter test", packages: both, imports: "org.junit.Assert org.junit.jupiter.api.Test", want: junitPlatform},
		{name: "kotlin.test on Jupiter", packages: both + " org.junit.runner kotlin.test.junit5", imports: "kotlin.test.Test", want: junitPlatform},
		{name: "kotlin.test on JUnit 4", packages: both + " org.junit.runner kotlin.test.junit", imports: "kotlin.test.Test"},
		{name: "kotlin.test assertions in a JUnit 4 test", packages: both + " org.junit.runner kotlin.test.junit5", imports: "kotlin.test.assertEquals org.junit.Test"},
		{name: "tests inherited where the lock has only Jupiter", packages: both, imports: "acme.Base", want: junitPlatform},
		{name: "tests inherited where the lock has both", packages: both + " org.junit.runner", imports: "acme.Base"},
		{name: "chosen where the lock has both", packages: both + " org.junit.runner", imports: "acme.Base", attr: runnerAttr, value: junitPlatform, want: junitPlatform},
		{name: "Kotest", packages: both + " org.junit.runner io.kotest.runner.junit.platform", imports: "io.kotest.core.spec.style.StringSpec org.junit.Test", want: junitPlatform},
		{name: "Kotest without its runner", packages: both + " org.junit.runner", imports: "io.kotest.core.spec.style.StringSpec"},
		{name: "Kotest without the launcher", packages: "io.kotest.runner.junit.platform", imports: "io.kotest.core.spec.style.StringSpec"},
		{name: "Kotest specs inherited", packages: both + " org.junit.runner io.kotest.runner.junit.platform", imports: "acme.Base io.kotest.matchers.shouldBe", want: junitPlatform},
		{name: "Kotest matchers in a JUnit 4 test", packages: both + " org.junit.runner io.kotest.runner.junit.platform", imports: "io.kotest.matchers.shouldBe org.junit.Test"},
		{name: "own runtime deps", packages: both, imports: "org.junit.jupiter.api.Test", attr: junitDepsAttr, value: "//app:driver", want: junitPlatform},
		{name: "own main class", packages: both, imports: "org.junit.jupiter.api.Test", attr: "main_class", value: "acme.Main"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			packages := strings.Fields(tc.packages)
			dotFile(t, root, LockName("maven"), `{"version": "2", "packages": {"acme:all": ["`+strings.Join(packages, `", "`)+`"]}}`)
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			old := rule.NewRule(kind, "app_test")
			if tc.attr != "" {
				var value any = tc.value
				if tc.attr == junitDepsAttr {
					value = []string{tc.value}
				}
				old.SetAttr(tc.attr, value)
			}
			args := language.GenerateArgs{Config: cfg, File: &rule.File{Rules: []*rule.Rule{old}}}
			r := rule.NewRule(kind, "app_test")
			r.SetPrivateAttr(junitKey, junitUseOf(ParsedSource{Imports: strings.Fields(tc.imports)}))
			setJVMRunner(args, r, testRunner(cfg, As[junitUse](r.PrivateAttr(junitKey))))
			if r.AttrString(runnerAttr) != tc.want {
				t.Errorf("runner = %q, want %q", r.AttrString(runnerAttr), tc.want)
			}
			deps := UnionStrings(r.AttrStrings(junitDepsAttr), old.AttrStrings(junitDepsAttr))
			var want []string
			if tc.want != "" {
				want = []string{"@maven//:acme_all"}
			}
			if tc.attr == junitDepsAttr {
				want = append([]string{tc.value}, want...)
			}
			slices.Sort(want)
			if !slices.Equal(deps, want) {
				t.Errorf("runtime_deps = %q, want %q", deps, want)
			}
		})
	}
}
