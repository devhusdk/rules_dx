package common

import (
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestXunit2WithoutItsRunnerPackageIsNamed(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, LockName("nuget"), `{"ecosystem": "nuget", "packages": [{"name": "xunit.assert", "provides": ["xunit.assert"]}]}`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	TakeSkippedFiles()
	args := language.GenerateArgs{Config: cfg, Rel: "app"}
	setDotnetRunner(args, rule.NewRule("csharp_test", "app_test"), ImportSet{}, []ParsedSource{{Imports: []string{"Xunit"}}})
	notices := TakeSkippedFiles()
	if len(notices) != 1 || !strings.Contains(notices[0].Message, "dx add --apply nuget:xunit.runner.utility") {
		t.Fatalf("notices = %v", notices)
	}
}

func TestDotnetTestRunner(t *testing.T) {
	const kind = "csharp_test"
	for _, tc := range []struct {
		name, packages, imports, handwritten string
		main                                 bool
		want, wantImport                     string
	}{
		{name: "NUnit", packages: "NUnit NUnitLite", imports: "NUnit.Framework", want: "nunit", wantImport: "NUnitLite"},
		{name: "NUnit without its runner package", packages: "NUnit", imports: "NUnit.Framework"},
		{name: "xunit v3", packages: "xunit.v3 xunit.runner.utility", imports: "Xunit", want: "xunit", wantImport: "xunit.v3"},
		{name: "xunit v3 through an MTP package", packages: "xunit.v3.mtp-v2 xunit.v3.runner.inproc.console", imports: "Xunit", want: "xunit", wantImport: "xunit.v3.runner.inproc.console"},
		{name: "xunit v2", packages: "xunit.assert xunit.runner.utility", imports: "Xunit.Abstractions", want: "xunit_v2", wantImport: "xunit.runner.utility"},
		{name: "xunit v2 without its runner package", packages: "xunit.assert", imports: "Xunit"},
		{name: "only one of two frameworks can run", packages: "NUnit xunit.runner.utility", imports: "NUnit.Framework Xunit", want: "xunit_v2", wantImport: "xunit.runner.utility"},
		{name: "both frameworks can run", packages: "NUnitLite xunit.runner.utility", imports: "NUnit.Framework Xunit"},
		{name: "chosen when both frameworks can run", packages: "NUnitLite xunit.runner.utility", imports: "NUnit.Framework Xunit", handwritten: "xunit_v2", want: "xunit_v2", wantImport: "xunit.runner.utility"},
		{name: "own entry point", packages: "NUnitLite", imports: "NUnit.Framework", handwritten: "nunit", main: true},
		{name: "handwritten runner stays", packages: "NUnitLite", imports: "Acme", handwritten: "xunit", want: "xunit", wantImport: "xunit.v3"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			var packages []string
			for name := range strings.FieldsSeq(tc.packages) {
				packages = append(packages, `{"name": "`+name+`", "provides": ["`+name+`"]}`)
			}
			dotFile(t, root, LockName("nuget"), `{"ecosystem": "nuget", "packages": [`+strings.Join(packages, ",")+`]}`)
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			old := rule.NewRule(kind, "app_test")
			if tc.handwritten != "" {
				old.SetAttr(runnerAttr, tc.handwritten)
			}
			args := language.GenerateArgs{Config: cfg, File: &rule.File{Rules: []*rule.Rule{old}}}
			r := rule.NewRule(kind, "app_test")
			got := setDotnetRunner(args, r, ImportSet{}, []ParsedSource{{Imports: strings.Fields(tc.imports), Main: tc.main}})
			if r.AttrString(runnerAttr) != tc.want || strings.Join(got.Names, ",") != tc.wantImport {
				t.Errorf("runner = %q with imports %q, want %q with %q", r.AttrString(runnerAttr), got.Names, tc.want, tc.wantImport)
			}
		})
	}
}
