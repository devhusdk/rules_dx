package swift

import (
	"encoding/json"
	"maps"
	"os"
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
	if got := l.Imports(nil, rule.NewRule(BinaryKind, "greeter"), nil); got != nil {
		t.Errorf("binary without a module_name indexed: %v", got)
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

func TestATestImportsTheModuleOfABinary(t *testing.T) {
	const program = `swift_binary(name = "tool", srcs = ["tool/main.swift"], module_name = "Tool")
`
	files := map[string]string{"tool/main.swift": "print(1)\n", "ToolTests.swift": "@testable import Tool\nimport XCTest\n"}
	for _, tc := range []struct{ name, build, want string }{
		{"a binary", program, `[":tool"]`},
		{"a library of that name", program + `swift_library(name = "kit", srcs = ["kit/kit.swift"], module_name = "Tool")
`, `[":kit"]`},
		{"a resolve mapping", "# gazelle:resolve swift Tool //mapped\n" + program, `["//mapped"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.CheckMergedDepsAt(t, NewLanguage, "Tests/AppTests", files, tc.build, tc.want)
		})
	}
}

func TestALibraryDoesNotImportTheModuleOfABinary(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "swift_binary(name = \"tool\", srcs = [\"tool/main.swift\"], module_name = \"Tool\")\n", fixture.Step{
		Write:   map[string]string{"tool/main.swift": "print(1)\n", "Kit.swift": "import Tool\n"},
		Want:    map[string]string{"demo.srcs": `["Kit.swift"]`},
		Refused: []string{"swift: //pkg/demo: unresolved import \"Tool\"; no swiftpm.lock.json is in scope; for a package from Package.swift, declare swiftpm.lock.json in MODULE.bazel with a lock tag of @rules_dx//swift:extensions.bzl, and run dx generate --apply; add a swift_library with that name or module_name, or an exact # gazelle:resolve swift mapping; or add \"# gazelle:dx_ignore_import swift Tool\" to pkg/demo/BUILD.bazel"},
	})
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

func TestGenerateFollowsTheSwiftModeOfThePackage(t *testing.T) {
	manifest := func(tools, arguments string) string {
		return "// swift-tools-version:" + tools + "\nimport PackageDescription\n\nlet package = Package(name: \"greet\"" + arguments + ")\n"
	}
	for _, tc := range []struct{ name, manifest, want string }{
		{"tools 4.0", manifest("4.0", ""), `"4"`},
		{"tools 4.2", manifest(" 4.2", ""), `"4.2"`},
		{"tools 5", manifest(" 5.9", ""), `"5"`},
		{"tools 6", manifest(" 6.0", ""), ""},
		{"declared mode below the tools version", manifest("6.0", ", swiftLanguageModes: [.v5]"), `"5"`},
		{"highest declared mode", manifest("5.9", `, swiftLanguageVersions: [.v4_2, .version("5")]`), `"5"`},
		{"declared Swift 6", manifest("5.9", ", swiftLanguageVersions: [.v5, .v6]"), ""},
		{"computed modes", manifest("5.9", ", swiftLanguageModes: modes"), ""},
		{"tools 6 package with targets", manifest("6.0", `, targets: [.target(name: "demo", path: ".")]`), `"6"`},
		{"older tools with targets", manifest("5.9", `, targets: [.target(name: "demo", path: ".")]`), `"5"`},
		{"no tools version", "import PackageDescription\nlet package = Package(name: \"greet\")\n", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "", fixture.Step{
				Write: map[string]string{"Package.swift": tc.manifest, "Greet.swift": "public let greeting = 1\n"},
				Want:  map[string]string{"demo.language_mode": tc.want},
			})
		})
	}
}

func TestGenerateNamesTheSwiftPMPackageOfEveryModule(t *testing.T) {
	const manifest = "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \"greet-kit\", targets: [.target(name: \"demo\", path: \".\")])\n"
	fixture.Rerun(t, NewLanguage, "", fixture.Step{
		Write: map[string]string{"Package.swift": manifest, "Greet.swift": "public let greeting = 1\n"},
		Want:  map[string]string{"demo.package_name": `"greet-kit"`},
	})
}

func TestGenerateKeepsAHandwrittenSwiftModeOutsideAPackage(t *testing.T) {
	const build = "swift_library(\n    name = \"demo\",\n    srcs = [\"Greet.swift\"],\n    language_mode = \"5\",\n)\n"
	fixture.Rerun(t, NewLanguage, build, fixture.Step{
		Write: map[string]string{"Greet.swift": "public let greeting = 1\n"},
		Want:  map[string]string{"demo.language_mode": `"5"`},
	})
}

func TestGenerateDeclaresTheResourcesOfATarget(t *testing.T) {
	const manifest = "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \"demo\", targets: [.target(name: \"demo\", path: \".\", resources: [.copy(\"Data\"), .process(\"list.txt\"), .copy(\"gone\")])])\n"
	fixture.Rerun(t, NewLanguage, "", fixture.Step{
		Write:   map[string]string{"Package.swift": manifest, "Greet.swift": "public let greeting = 1\n", "Data/area.txt": "1\n", "list.txt": "1\n"},
		Want:    map[string]string{"demo.resources": `glob(["Data/**","list.txt",],allow_empty=True,)`, "demo.copied_resources": `["Data"]`},
		Skipped: []string{"pkg/demo/gone is a resource of target \"demo\" in Package.swift, but does not exist"},
	})
}

func TestGenerateSkipsPackagePlugins(t *testing.T) {
	const plugin = "import Foundation\nimport PackagePlugin\n\n@main\nstruct Docs: CommandPlugin {}\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{
			Write:   map[string]string{"Docs.swift": plugin, "Greet.swift": "public let greeting = 1\n"},
			Want:    map[string]string{"demo.srcs": `["Greet.swift"]`, "Docs": ""},
			Skipped: []string{"pkg/demo/Docs.swift is compiled by no target: it is part of a SwiftPM plugin, and only SwiftPM can build those"},
		},
	)
}

func TestGenerateSkipsTheRunnerOfAFlutterApp(t *testing.T) {
	runner := map[string]string{
		"AppDelegate.swift": "import Flutter\nimport UIKit\n\n@main\nclass AppDelegate: FlutterAppDelegate {}\n",
		"Helper.swift":      "let answer = 42\n",
	}
	const reason = " is in no target: its folder imports the Flutter framework, and the Flutter tool builds those files"
	t.Run("skipped", func(t *testing.T) {
		fixture.Rerun(t, NewLanguage, "", fixture.Step{
			Write:   runner,
			Want:    map[string]string{"demo": "", "demo_app": ""},
			Skipped: []string{"pkg/demo/AppDelegate.swift" + reason, "pkg/demo/Helper.swift" + reason},
		})
	})
	t.Run("macos", func(t *testing.T) {
		fixture.Rerun(t, NewLanguage, "", fixture.Step{
			Write:   map[string]string{"MainFlutterWindow.swift": "import Cocoa\nimport FlutterMacOS\n"},
			Want:    map[string]string{"demo": ""},
			Skipped: []string{"pkg/demo/MainFlutterWindow.swift" + reason},
		})
	})
	t.Run("a written target", func(t *testing.T) {
		fixture.Rerun(t, NewLanguage, "swift_library(\n    name = \"runner\",\n    srcs = [\"AppDelegate.swift\"],\n    module_name = \"Runner\",\n    deps = [\"//third_party:flutter\"],\n)\n", fixture.Step{
			Write:   runner,
			Want:    map[string]string{"runner.srcs": `["AppDelegate.swift"]`, "runner.deps": `["//third_party:flutter"]`, "demo.srcs": `["Helper.swift"]`},
			Notices: []string{"swift: //pkg/demo:runner: unresolved import \"Flutter\"; no swiftpm.lock.json is in scope; for a package from Package.swift, declare swiftpm.lock.json in MODULE.bazel with a lock tag of @rules_dx//swift:extensions.bzl, and run dx generate --apply; add a swift_library with that name or module_name, or an exact # gazelle:resolve swift mapping; or add \"# gazelle:dx_ignore_import swift Flutter\" to pkg/demo/BUILD.bazel"},
		})
	})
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

func TestGenerateRefusesTargetsThatShareAFolder(t *testing.T) {
	const manifest = "// swift-tools-version: 6.0\nimport PackageDescription\n\nlet package = Package(name: \"demo\", targets: [\n    .target(name: \"Core\", path: \"Sources\", sources: [\"core\"]),\n    .target(name: \"Extra\", path: \"Sources\", sources: [\"extra\"]),\n])\n"
	lang := NewLanguage()
	fixture.Generate(t, lang, map[string]string{"pkg/demo/Package.swift": manifest, "pkg/demo/App.swift": "let answer = 42\n"}, []string{"App.swift", "Package.swift"})
	errors := common.MustAs[interface{ Errors() []string }](lang).Errors()
	if len(errors) != 1 || !strings.Contains(errors[0], `targets "Core" and "Extra" share the folder "Sources"`) {
		t.Errorf("errors = %q", errors)
	}
}

func TestGenerateSkipsTheLinuxTestListOutsideEveryTarget(t *testing.T) {
	const manifest = "// swift-tools-version: 5.5\nimport PackageDescription\n\nlet package = Package(name: \"demo\", targets: [.target(name: \"Greeter\")])\n"
	fixture.Rerun(t, NewLanguage, "", fixture.Step{
		Write:   map[string]string{"Package.swift": manifest, "LinuxMain.swift": "import XCTest\n\nXCTMain([])\n"},
		Want:    map[string]string{"demo": ""},
		Skipped: []string{"pkg/demo/LinuxMain.swift is in no target of Package.swift"},
	})
}

func TestGenerateBuildsATargetOnlyWherePackageSwiftDeclaresIt(t *testing.T) {
	only := func(systems ...string) string {
		entries := ""
		for _, system := range systems {
			entries += `"@platforms//os:` + system + `":[],`
		}
		return "select({" + entries + `"//conditions:default":["@platforms//:incompatible"]})`
	}
	except := func(system string) string {
		return `select({"@platforms//os:` + system + `":["@platforms//:incompatible",],"//conditions:default":[]})`
	}
	declare := func(before, after string) string {
		return "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \"demo\")\n" + before + "package.targets.append(.target(name: \"demo\", path: \".\"))\n" + after
	}
	for _, tc := range []struct{ name, manifest, want string }{
		{"unconditional", declare("", ""), ""},
		{"one system", declare("#if os(macOS)\n", "#endif\n"), only("macos")},
		{"either of two", declare("#if os(macOS) || os(Linux)\n", "#endif\n"), only("linux", "macos")},
		{"all but one", declare("#if !os(Windows)\n", "#endif\n"), except("windows")},
		{"else", declare("#if os(Windows)\n#else\n", "#endif\n"), except("windows")},
		{"else of a negation", declare("#if !os(Windows)\n#else\n", "#endif\n"), only("windows")},
		{"elseif", declare("#if os(macOS)\n#elseif os(Linux)\n", "#endif\n"), only("linux")},
		{"else after elseif", declare("#if os(macOS)\n#elseif os(Linux)\n#else\n", "#endif\n"), `select({"@platforms//os:linux":["@platforms//:incompatible",],"@platforms//os:macos":["@platforms//:incompatible",],"//conditions:default":[]})`},
		{"nested in an unrelated check", declare("#if os(Linux)\n#if compiler(>=5.9)\n", "#endif\n#endif\n"), only("linux")},
		{"a check that says nothing of the system", declare("#if canImport(Darwin)\n", "#endif\n"), ""},
		{"a system and something else", declare("#if os(macOS) && compiler(>=5.9)\n", "#endif\n"), ""},
		{"after the block", declare("#if os(macOS)\n#endif\n", ""), ""},
		{"both branches", "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \"demo\")\n#if os(macOS)\npackage.targets.append(.target(name: \"demo\", path: \".\"))\n#else\npackage.targets.append(.target(name: \"demo\", path: \".\"))\n#endif\n", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "", fixture.Step{
				Write: map[string]string{"Package.swift": tc.manifest, "Greet.swift": "public let greeting = 1\n"},
				Want:  map[string]string{"demo.target_compatible_with": tc.want},
			})
		})
	}
}

func TestGenerateReplacesOnlyItsOwnPlatformCondition(t *testing.T) {
	const manifest = "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \"demo\", targets: [.target(name: \"demo\", path: \".\")])\n"
	for _, tc := range []struct{ name, written, want string }{
		{"a condition the manifest dropped", `select({"@platforms//os:macos": [], "//conditions:default": ["@platforms//:incompatible"]})`, ""},
		{"a hand-written list", `["@platforms//os:macos"]`, `["@platforms//os:macos"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := "swift_library(\n    name = \"demo\",\n    srcs = [\"Greet.swift\"],\n    target_compatible_with = " + tc.written + ",\n)\n"
			fixture.Rerun(t, NewLanguage, build, fixture.Step{
				Write: map[string]string{"Package.swift": manifest, "Greet.swift": "public let greeting = 1\n"},
				Want:  map[string]string{"demo.target_compatible_with": tc.want},
			})
		})
	}
}

func TestGenerateTreatsTheExcludedFoldersOfATestTargetAsItsData(t *testing.T) {
	const manifest = "// swift-tools-version:6.0\nimport PackageDescription\n\nlet package = Package(name: \"demo\", targets: [.testTarget(name: \"demo\", path: \".\", exclude: [\"Snapshots\", \"CMakeLists.txt\", \"gone\", \"Data\"], resources: [.copy(\"Data\")])])\n"
	fixture.Rerun(t, NewLanguage, "", fixture.Step{
		Write: map[string]string{
			"Package.swift": manifest, "GreetTests.swift": "import XCTest\n", "CMakeLists.txt": "1\n",
			"Snapshots/run.bash": "#!/bin/bash\n", "Data/area.txt": "1\n",
		},
		Want: map[string]string{"demo.data": `glob(["Snapshots/**"],allow_empty=True,)`},
	})
}

func TestOnlyTheExcludedFoldersOfATestTargetHoldFixtures(t *testing.T) {
	const manifest = "// swift-tools-version:6.0\nimport PackageDescription\n\nlet package = Package(name: \"demo\", targets: [.testTarget(name: \"DemoTests\", exclude: [\"Snapshots\"]), .target(name: \"Demo\", exclude: [\"scripts\"])])\n"
	config := fixture.Args(t, "", map[string]string{
		"Package.swift": manifest, "Tests/DemoTests/Snapshots/run.bash": "", "Sources/Demo/scripts/run.bash": "",
	}, []string{"Package.swift"}).Config
	for file, want := range map[string]bool{
		"Tests/DemoTests/Snapshots/run.bash": true,
		"Tests/DemoTests/run.bash":           false,
		"Sources/Demo/scripts/run.bash":      false,
		"run.bash":                           false,
	} {
		if got := common.IsFixtureFile(config, file); got != want {
			t.Errorf("IsFixtureFile(%q) = %v, want %v", file, got, want)
		}
	}
}

func TestANestedPackageWithItsOwnDependenciesGetsNoTargets(t *testing.T) {
	manifest := func(dependencies string) string {
		return "// swift-tools-version: 6.0\nimport PackageDescription\n\nlet package = Package(name: \"p\", dependencies: [" + dependencies + "], targets: [.target(name: \"Bench\")])\n"
	}
	const log = `.package(url: "https://github.com/apple/swift-log.git", from: "1.0.0")`
	const benchmark = `.package(url: "https://github.com/ordo-one/Package-Benchmark", from: "1.0.0")`
	for _, tc := range []struct {
		name, root, nested string
		locked, generated  bool
		skipped            []string
	}{
		{name: "a dependency the root lacks", root: manifest(log), nested: manifest(log + ", " + benchmark), skipped: []string{"bench/Package.swift depends on package-benchmark, which the root Package.swift does not declare, so no target of this package is generated: add it to the root Package.swift to build them"}},
		{name: "only dependencies of the root", root: manifest(log), nested: manifest(`.package(path: ".."), ` + log), generated: true},
		{name: "no root package", nested: manifest(benchmark), generated: true},
		{name: "a lock of its own", root: manifest(log), nested: manifest(benchmark), locked: true, generated: true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			common.TakeSkippedFiles()
			files := map[string]string{"bench/Package.swift": tc.nested, "bench/Sources/Bench/Bench.swift": "public let one = 1\n"}
			if tc.root != "" {
				files["Package.swift"] = tc.root
			}
			if tc.locked {
				files["bench/swiftpm.lock.json"] = "{}"
			}
			result := fixture.GenerateAt(t, NewLanguage(), "bench/Sources/Bench", files, []string{"Bench.swift"})
			if got := len(result.Gen) > 0; got != tc.generated {
				t.Errorf("generated = %v, want %v", got, tc.generated)
			}
			var skipped []string
			for _, notice := range common.TakeSkippedFiles() {
				skipped = append(skipped, notice.Message)
			}
			if !slices.Equal(skipped, tc.skipped) {
				t.Errorf("skipped = %q, want %q", skipped, tc.skipped)
			}
		})
	}
}
