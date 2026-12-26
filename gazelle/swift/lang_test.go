package swift

import (
	"encoding/json"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/rules_go/go/runfiles"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestImportsUsesModuleName(t *testing.T) {
	l := &swiftLang{}
	plain := rule.NewRule(LibraryKind, "greeter")
	if got := l.Imports(nil, plain, nil); len(got) != 1 || got[0].Imp != "greeter" {
		t.Errorf("Imports = %v", got)
	}
	dashed := rule.NewRule(LibraryKind, "nine-lives")
	if got := l.Imports(nil, dashed, nil); len(got) != 1 || got[0].Imp != "nine_lives" {
		t.Errorf("Imports = %v", got)
	}
	named := rule.NewRule(LibraryKind, "greeter")
	named.SetAttr("module_name", "Greeter")
	if got := l.Imports(nil, named, nil); len(got) != 1 || got[0].Imp != "Greeter" {
		t.Errorf("Imports = %v", got)
	}
	if got := l.Imports(nil, rule.NewRule(TestKind, "t"), nil); got != nil {
		t.Errorf("test rule indexed: %v", got)
	}
}

func TestAModuleOfTheRepoWinsOverTheSystem(t *testing.T) {
	merged := fixture.MergeDeps(t, NewLanguage, map[string]string{
		"os/os.swift":           "public let version = 1\n",
		"cluster/cluster.swift": "import Foundation\n",
		"demo.swift":            "import Dispatch\nimport Distributed\nimport os\n",
	}, `swift_library(name = "os", srcs = ["os/os.swift"])
swift_library(name = "cluster", srcs = ["cluster/cluster.swift"], module_name = "Distributed")
`)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte(merged))
	if err != nil {
		t.Fatal(err)
	}
	deps := make(map[string]string)
	for _, r := range file.Rules {
		deps[r.Name()] = strings.Join(r.AttrStrings("deps"), ",")
	}
	if want := map[string]string{"os": "", "cluster": "", "app": ":cluster,:os"}; !maps.Equal(deps, want) {
		t.Errorf("deps = %v, want %v", deps, want)
	}
}

func TestIsTestSource(t *testing.T) {
	if !IsTestSource("GreeterTests.swift") || IsTestSource("Greeter.swift") {
		t.Error("IsTestSource classifies wrongly")
	}
}

func TestModuleNameIsTheDefaultOfTheRule(t *testing.T) {
	path, err := runfiles.Rlocation(os.Getenv("MODULE_NAMES"))
	if err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var names map[string]string
	if err = json.Unmarshal(data, &names); err != nil {
		t.Fatal(err)
	}
	if len(names) == 0 {
		t.Fatalf("%s names no module", path)
	}
	for in, want := range names {
		if got := ModuleName(in); got != want {
			t.Errorf("ModuleName(%q) = %q, want %q", in, got, want)
		}
	}
	for name := range reservedNames {
		if _, ok := names[name]; !ok {
			t.Errorf("the rule does not reserve %q", name)
		}
	}
}

func TestGenerateReportsAnUnreadableSourceOfAHandwrittenRule(t *testing.T) {
	fixture.CheckReads(t, NewLanguage, "pkg/demo/App.swift", func(t *testing.T) language.GenerateArgs {
		args := fixture.Args(t, "pkg/demo", map[string]string{
			"pkg/demo/App.swift": "import UIKit\n@main\nclass App: UIResponder, UIApplicationDelegate {}\n",
		}, []string{"App.swift"})
		file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte("swift_library(\n    name = \"phone\",\n    srcs = [\"App.swift\"],\n    module_name = \"Phone\",\n)\n"))
		if err != nil {
			t.Fatal(err)
		}
		args.File = file
		return args
	})
}

func TestGenerateSkipsPackageManifests(t *testing.T) {
	const manifest = "// swift-tools-version: 6.0\nimport PackageDescription\n\nlet package = Package(name: \"greet\")\n"
	const greet = "public let greeting = 1\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  map[string]string
	}{
		{"with sources", map[string]string{"Package.swift": manifest, "Package@swift-5.swift": manifest, "Package@swift-5.10.1.swift": manifest, "Greet.swift": greet}, map[string]string{"demo.srcs": `["Greet.swift"]`}},
		{"alone", map[string]string{"Package.swift": manifest}, map[string]string{"demo": ""}},
		{"a type named Package", map[string]string{"Package.swift": "public struct Package {}\n"}, map[string]string{"demo.srcs": `["Package.swift"]`}},
		{"another file name", map[string]string{"PackageWriter.swift": greet}, map[string]string{"demo.srcs": `["PackageWriter.swift"]`}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "", fixture.Step{Write: tc.files, Want: tc.want})
		})
	}
}

func TestGenerateSkipsPackagePlugins(t *testing.T) {
	const plugin = "import Foundation\nimport PackagePlugin\n\n@main\nstruct Docs: CommandPlugin {}\n"
	common.TakeSkippedFiles()
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"Docs.swift": plugin, "Greet.swift": "public let greeting = 1\n"}, Want: map[string]string{"demo.srcs": `["Greet.swift"]`, "Docs": ""}},
	)
	var skipped []string
	for _, notice := range common.TakeSkippedFiles() {
		skipped = append(skipped, path.Base(notice.Path))
	}
	if !slices.Contains(skipped, "Docs.swift") || slices.Contains(skipped, "Greet.swift") {
		t.Errorf("skipped files = %q, want only Docs.swift", skipped)
	}
}

func TestGenerateMain(t *testing.T) {
	const main = "import demo\n\n@main\nstruct Tool {\n  static func main() {}\n}\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"Tool.swift": main, "Greet.swift": "public let greeting = 1\n"}, Want: map[string]string{"demo.srcs": `["Greet.swift"]`, "Tool": BinaryKind, "Tool.srcs": `["Tool.swift"]`, "Tool.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"main.swift": "print(1)\n"}, Want: map[string]string{"demo.srcs": `["Greet.swift"]`, "Tool": BinaryKind, "main.srcs": `["main.swift"]`, "main.deps": `[":demo"]`}},
		fixture.Step{Remove: []string{"Tool.swift", "main.swift"}, Want: map[string]string{"demo": LibraryKind, "Tool": "", "main": ""}},
	)
}

func TestGenerateMainKeepsHandwrittenBinary(t *testing.T) {
	const build = "swift_binary(\n    name = \"cli\",\n    srcs = [\n        \"Options.swift\",\n        \"main.swift\",\n    ],\n)\n"
	merged := fixture.Rerun(t, NewLanguage, build,
		fixture.Step{Write: map[string]string{"Options.swift": "let x = 1\n", "main.swift": "print(x)\n", "Demo.swift": "public let y = 1\n"}, Want: map[string]string{"demo.srcs": `["Demo.swift"]`, "main": ""}},
	)
	if got := string(merged.Format()); !strings.Contains(got, build) {
		t.Errorf("the handwritten binary changed in\n%s", got)
	}
}
