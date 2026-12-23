package swift

import (
	"path/filepath"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestImportsUsesModuleName(t *testing.T) {
	l := &swiftLang{}
	plain := rule.NewRule(LibraryKind, "greeter")
	if got := l.Imports(nil, plain, nil); len(got) != 1 || got[0].Imp != "greeter" {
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

func TestIsTestSource(t *testing.T) {
	if !IsTestSource("GreeterTests.swift") || IsTestSource("Greeter.swift") {
		t.Error("IsTestSource classifies wrongly")
	}
}

func TestModuleName(t *testing.T) {
	for in, want := range map[string]string{"greeter": "greeter", "9lives": "_9lives"} {
		if got := ModuleName(in); got != want {
			t.Errorf("ModuleName(%q) = %q, want %q", in, got, want)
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
