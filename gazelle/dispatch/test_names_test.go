package dispatch

import (
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestTwoTestsWithOneNameAreRefused(t *testing.T) {
	for _, tc := range []struct {
		lang, first, second, want string
	}{
		{"javascript", "a.test.js", "a.spec.js", `normalized name "a_test" claimed by a.spec.js, a.test.js`},
		{"lua", "a-b_test.lua", "a_b_test.lua", `normalized name "a_b_test" claimed by a-b_test.lua, a_b_test.lua`},
		{"perl", "t/a-b.t", "t/a_b.t", `normalized name "a_b_test" claimed by t/a-b.t, t/a_b.t`},
		{"php", "tests/AATest.php", "tests/sub/AATest.php", `normalized name "aa_test" claimed by tests/AATest.php, tests/sub/AATest.php`},
		{"typescript", "a.test.ts", "a.spec.ts", `normalized name "a_test" claimed by a.spec.ts, a.test.ts`},
	} {
		t.Run(tc.lang, func(t *testing.T) {
			var regular []string
			for _, src := range []string{tc.first, tc.second} {
				if !strings.Contains(src, "/") {
					regular = append(regular, src)
				}
			}
			got := fixture.Refuse(t, composedByName()[tc.lang](), map[string]string{
				"pkg/demo/" + tc.first:  "\n",
				"pkg/demo/" + tc.second: "\n",
			}, regular)
			fixture.WantRefusal(t, got, tc.want)
		})
	}
}
