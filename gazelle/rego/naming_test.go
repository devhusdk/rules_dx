package rego

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestIsTestSource(t *testing.T) {
	for name, want := range map[string]bool{
		"greet_test.rego": true,
		"greet.rego":      false,
		"test.rego":       false,
		"greet_test.go":   false,
	} {
		if got := IsTestSource(name); got != want {
			t.Errorf("IsTestSource(%q) = %v, want %v", name, got, want)
		}
	}
}

func TestTargetsFollowTheTestsInAFile(t *testing.T) {
	const policy, test = "package demo\nallow if input.ok\n", "test_allow if allow\n"
	fixture.Rerun(t, NewLanguage, `rego_test(name = "written", srcs = ["own.rego"])
`,
		fixture.Step{
			Write: map[string]string{"policy.rego": policy + test, "own.rego": "package demo\n" + test, "test_policy.rego": "package demo\n" + test, "old_test.rego": "package demo\n" + test},
			Want: map[string]string{
				"demo.srcs": `["policy.rego"]`, "policy_inline_test.srcs": `["policy.rego"]`, "test_policy": TestKind, "old_test": TestKind,
				"written": TestKind, "own_inline_test": "",
			},
		},
		fixture.Step{
			Write:  map[string]string{"policy.rego": policy},
			Remove: []string{"test_policy.rego", "old_test.rego"},
			Want: map[string]string{
				"demo.srcs": `["policy.rego"]`, "policy_inline_test": "", "test_policy": "", "old_test": "", "written": TestKind,
			},
		},
	)
}

func TestCandidates(t *testing.T) {
	cases := map[string][]string{
		"authz.rules.allow": {"authz.rules", "authz"},
		"authz.allow":       {"authz"},
		"authz":             nil,
	}
	for name, want := range cases {
		if got := Candidates(name); !slices.Equal(got, want) {
			t.Errorf("Candidates(%q) = %q, want %q", name, got, want)
		}
	}
}

func TestImportsReportUnreadableSource(t *testing.T) {
	fixture.CheckUnreadableSource(t, NewLanguage, LibraryKind, "srcs", "authz.rego")
}
