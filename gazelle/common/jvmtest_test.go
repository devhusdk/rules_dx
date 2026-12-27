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
		{name: "tests inherited where the lock has only Jupiter", packages: both, imports: "acme.Base", want: junitPlatform},
		{name: "tests inherited where the lock has both", packages: both + " org.junit.runner", imports: "acme.Base"},
		{name: "chosen where the lock has both", packages: both + " org.junit.runner", imports: "acme.Base", attr: runnerAttr, value: junitPlatform, want: junitPlatform},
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
				old.SetAttr(tc.attr, tc.value)
			}
			args := language.GenerateArgs{Config: cfg, File: &rule.File{Rules: []*rule.Rule{old}}}
			r := rule.NewRule(kind, "app_test")
			r.SetPrivateAttr(junitKey, junitOf(ParsedSource{Imports: strings.Fields(tc.imports)}))
			got := setJVMRunner(args, r, ImportSet{})
			if r.AttrString(runnerAttr) != tc.want {
				t.Errorf("runner = %q, want %q", r.AttrString(runnerAttr), tc.want)
			}
			if linked := slices.Equal(got.Names, junitPlatformPackages); linked != (tc.want != "") {
				t.Errorf("imports = %q with runner %q", got.Names, tc.want)
			}
		})
	}
}
