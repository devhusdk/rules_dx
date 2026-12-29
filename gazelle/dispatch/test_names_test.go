package dispatch

import (
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestARootLibraryWithATakenNameIsRefused(t *testing.T) {
	for _, tc := range []struct {
		lang, src, kind string
	}{
		{"lua", "a.lua", "lua_library"},
		{"perl", "A.pm", "perl_library"},
		{"php", "A.php", "php_library"},
	} {
		t.Run(tc.lang, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, map[string]string{tc.src: "\n"})
			lang := composedByName()[tc.lang]()
			result := lang.GenerateRules(language.GenerateArgs{
				Config:       &config.Config{RepoRoot: root, RepoName: "demo"},
				Dir:          root,
				File:         fixture.DirectivesFile(t, `filegroup(name = "demo")`),
				RegularFiles: []string{tc.src},
			})
			if len(result.Gen) != 0 {
				t.Fatalf("generated %d rules, want 0", len(result.Gen))
			}
			fixture.WantRefusal(t, fixture.Refusal(t, lang), `target name "demo" is claimed by generated `+tc.kind+`(`)
		})
	}
}

func TestTwoTestsWithOneNameAreRefused(t *testing.T) {
	for _, tc := range []struct {
		lang, first, second, content, want string
	}{
		{"javascript", "a-b.test.js", "a_b.test.js", "", `normalized name "a_b_test" claimed by a-b.test.js, a_b.test.js`},
		{"lua", "a-b_test.lua", "a_b_test.lua", "", `normalized name "a_b_test" claimed by a-b_test.lua, a_b_test.lua`},
		{"perl", "t/a-b.t", "t/a_b.t", "", `normalized name "a_b_test" claimed by t/a-b.t, t/a_b.t`},
		{"php", "tests/ABcTest.php", "tests/A_BcTest.php", "<?php\nclass ABcTest extends PHPUnit\\Framework\\TestCase {}", `normalized name "tests_a_bc_test" claimed by tests/ABcTest.php, tests/A_BcTest.php`},
		{"typescript", "a-b.test.ts", "a_b.test.ts", "", `normalized name "a_b_test" claimed by a-b.test.ts, a_b.test.ts`},
	} {
		t.Run(tc.lang, func(t *testing.T) {
			var regular []string
			for _, src := range []string{tc.first, tc.second} {
				if !strings.Contains(src, "/") {
					regular = append(regular, src)
				}
			}
			got := fixture.Refuse(t, composedByName()[tc.lang](), map[string]string{
				"pkg/demo/" + tc.first:  tc.content + "\n",
				"pkg/demo/" + tc.second: tc.content + "\n",
			}, regular)
			fixture.WantRefusal(t, got, tc.want)
		})
	}
}
