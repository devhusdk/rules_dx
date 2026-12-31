package swift

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestMisplacedTestsAreRefused(t *testing.T) {
	const manifest = "// swift-tools-version:5.9\nlet package = Package(name: \"demo\", targets: [.testTarget(name: \"Demo\", path: \"Checks\")])\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"outside Tests", map[string]string{"DemoTests.swift": ""}, []string{"swift: pkg/demo: pkg/demo/DemoTests.swift is a test, and it belongs under Tests/<Name>Tests/: mkdir -p pkg/demo/Tests/DemoTests && git mv pkg/demo/DemoTests.swift pkg/demo/Tests/DemoTests/DemoTests.swift"}},
		{"directly in Tests", map[string]string{"Tests/DemoTests.swift": ""}, []string{"swift: pkg/demo: pkg/demo/Tests/DemoTests.swift is a test, and it belongs under Tests/<Name>Tests/: mkdir -p pkg/demo/Tests/DemoTests && git mv pkg/demo/Tests/DemoTests.swift pkg/demo/Tests/DemoTests/DemoTests.swift"}},
		{"written rule", map[string]string{"sub/DemoTests.swift": "", "BUILD.bazel": "swift_test(\n    name = \"demo\",\n    srcs = [\"sub/DemoTests.swift\"],\n)\n"}, []string{"swift: pkg/demo: pkg/demo/sub/DemoTests.swift is a test, and it belongs under Tests/<Name>Tests/: mkdir -p pkg/demo/sub/Tests/DemoTests && git mv pkg/demo/sub/DemoTests.swift pkg/demo/sub/Tests/DemoTests/DemoTests.swift"}},
		{"in place", map[string]string{"Tests/DemoTests/unit/DemoTests.swift": "", "Demo.swift": ""}, nil},
		{"explicit testTarget path", map[string]string{"Package.swift": manifest, "Checks/DemoTests.swift": ""}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.CheckPackageRefusals(t, NewLanguage(), tc.files, true, tc.want)
		})
	}
}
