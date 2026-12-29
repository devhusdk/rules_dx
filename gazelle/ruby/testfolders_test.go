package ruby

import (
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestMisplacedTestsAreRefused(t *testing.T) {
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"spec outside spec", map[string]string{"demo_spec.rb": ""}, []string{"ruby: pkg/demo: pkg/demo/demo_spec.rb is a test, and it belongs under spec/: mkdir -p pkg/demo/spec && git mv pkg/demo/demo_spec.rb pkg/demo/spec/demo_spec.rb"}},
		{"test outside test", map[string]string{"demo_test.rb": ""}, []string{"ruby: pkg/demo: pkg/demo/demo_test.rb is a test, and it belongs under test/: mkdir -p pkg/demo/test && git mv pkg/demo/demo_test.rb pkg/demo/test/demo_test.rb"}},
		{"test under spec", map[string]string{"spec/unit/demo_test.rb": ""}, []string{"ruby: pkg/demo: pkg/demo/spec/unit/demo_test.rb is a test, and it belongs under test/: mkdir -p pkg/demo/test/unit && git mv pkg/demo/spec/unit/demo_test.rb pkg/demo/test/unit/demo_test.rb"}},
		{"written rule", map[string]string{"sub/demo_spec.rb": "", "BUILD.bazel": "ruby_test(\n    name = \"demo\",\n    srcs = [\"sub/demo_spec.rb\"],\n)\n"}, []string{"ruby: pkg/demo: pkg/demo/sub/demo_spec.rb is a test, and it belongs under spec/: mkdir -p pkg/demo/sub/spec && git mv pkg/demo/sub/demo_spec.rb pkg/demo/sub/spec/demo_spec.rb"}},
		{"in place", map[string]string{"spec/demo_spec.rb": "", "test/test_demo.rb": "", "demo.rb": ""}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := NewLanguage()
			args := fixture.Args(t, "pkg/demo", nil, nil)
			for name, content := range tc.files {
				fixture.Write(t, args.Dir, name, content)
				if !strings.Contains(name, "BUILD") && (tc.files["BUILD.bazel"] == "" || !strings.Contains(name, "/")) {
					args.RegularFiles = append(args.RegularFiles, name)
				}
			}
			if build := tc.files["BUILD.bazel"]; build != "" {
				file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte(build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = file
			}
			lang.GenerateRules(args)
			fixture.WantRefusals(t, lang, tc.want)
		})
	}
}

func TestMisplacedRailsTestsAreRefused(t *testing.T) {
	lang := common.MustAs[*rubyLang](NewLanguage())
	args := fixture.Args(t, "shop", nil, nil)
	requireRailsTestFolders(args, []string{"app/models/user_test.rb", "test/models/cart_test.rb"}, lang)
	fixture.WantRefusals(t, lang, []string{"ruby: shop: shop/app/models/user_test.rb is a test, and it belongs under test/: mkdir -p shop/test/models && git mv shop/app/models/user_test.rb shop/test/models/user_test.rb"})
}
