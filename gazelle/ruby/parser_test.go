package ruby

import (
	"reflect"
	"testing"
)

func TestParseImportsSingleRequire(t *testing.T) {
	got := ParseImports([]byte("require \"acme/widget\"\nrequire \"json\"\n"), "")
	want := []string{"acme/widget", "json"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsSingleQuotes(t *testing.T) {
	got := ParseImports([]byte("require 'rspec'\n"), "")
	want := []string{"rspec"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsRequireRelative(t *testing.T) {
	cases := []struct {
		src  string
		want []string
	}{
		{"require_relative \"../lib/foo\"\n", []string{"//pkg/lib/foo"}},
		{"require_relative \"../lib/foo.rb\"\n", []string{"//pkg/lib/foo"}},
		{"require_relative 'sub/x'\n", []string{"//pkg/app/sub/x"}},
		{"require_relative(\"sub/x\") if true\n", []string{"//pkg/app/sub/x"}},
		{"require_relative \"helper\"\nrequire \"rspec\"\n", []string{"rspec"}},
		{"require_relative \"./helper.rb\"\n", nil},
		{"require_relative \"/abs/x\"\n", nil},
		{"require_relative \"../../../x\"\n", nil},
		{"require_relative \"#{dir}/x\"\n", nil},
		{"# require_relative \"../lib/foo\"\n", nil},
		{"X = <<~T\n  require_relative \"../lib/foo\"\nT\n", nil},
	}
	for _, c := range cases {
		got := ParseImports([]byte(c.src), "pkg/app")
		if len(got) == 0 && len(c.want) == 0 {
			continue
		}
		if !reflect.DeepEqual(got, c.want) {
			t.Errorf("ParseImports(%q) = %v, want %v", c.src, got, c.want)
		}
	}
}

func TestParseImportsCommentsInert(t *testing.T) {
	got := ParseImports([]byte("# require \"acme/commented\"\nrequire \"json\"\n"), "")
	want := []string{"json"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsDedupedSorted(t *testing.T) {
	got := ParseImports([]byte("require \"zeta\"\nrequire \"alpha\"\nrequire \"zeta\"\n"), "")
	want := []string{"alpha", "zeta"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsBlockCommentsAndEmptyInert(t *testing.T) {
	got := ParseImports([]byte("=begin\nrequire \"acme/hidden\"\n=end\nrequire \"json\"\n"), "")
	want := []string{"json"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
	if got := ParseImports([]byte("require \" \"\nrequire \"json\"\n"), ""); !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports blank require = %v, want %v", got, want)
	}
	if got := ParseImports([]byte("require \"./local\"\nrequire \"json\"\n"), ""); !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports relative require = %v, want %v", got, want)
	}
}

func TestParsePackageAlwaysEmpty(t *testing.T) {
	if got, err := ParsePackage([]byte("module Demo; end\n")); err != nil || got != "" {
		t.Errorf("ParsePackage = %q, %v; want empty", got, err)
	}
}

func TestDefinesMain(t *testing.T) {
	if !DefinesMain([]byte("puts Hello.hello(\"world\") if __FILE__ == $0\n")) {
		t.Error("DefinesMain missed an executable guard")
	}
	if DefinesMain([]byte("# if __FILE__ == $0\nmodule Demo; end\n")) {
		t.Error("DefinesMain matched a commented guard")
	}
	if DefinesMain([]byte("DOC = <<~TXT\n  puts 1 if __FILE__ == $0\nTXT\n")) {
		t.Error("DefinesMain matched a guard inside a heredoc")
	}
	if DefinesMain([]byte("module Demo; end\n")) {
		t.Error("DefinesMain matched a library source")
	}
}

func TestIsStdLib(t *testing.T) {
	for _, imp := range []string{"json", "yaml", "net/http", "fileutils", "securerandom", "open3", "io/console", "rbconfig", "English", "tempfile", "socket", "zlib", "json/add/core", "enumerator", "win32ole"} {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
	for _, imp := range []string{"rspec", "acme/widget", "rake", "net/ssh", "bigdecimal", "base64", "csv", "json/nonexistent"} {
		if IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = true, want false", imp)
		}
	}
}

func TestNormalizeImportStripsSo(t *testing.T) {
	checkImports(t, "require \"etc.so\"\n", []string{"etc"})
}

func checkImports(t *testing.T, src string, want []string) {
	t.Helper()
	got := ParseImports([]byte(src), "")
	if len(got) == 0 && len(want) == 0 {
		return
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports(%q) = %v, want %v", src, got, want)
	}
}

func TestParseImportsParenAndModifier(t *testing.T) {
	checkImports(t, "require(\"a\")\nrequire \"b\" if x\nrequire 'c' unless defined?(C)\nrequire(\"d\") if y\n",
		[]string{"a", "b", "c", "d"})
}

func TestParseImportsHeredocInert(t *testing.T) {
	src := "x = <<~RUBY\n  require \"ghost\"\nRUBY\nrequire \"a\"\n" +
		"y = <<-'EOS'\n  require \"ghost\"\n  EOS\nrequire \"b\"\n" +
		"z = <<SQL\nrequire \"ghost\"\nSQL\nrequire \"json\"\n"
	checkImports(t, src, []string{"a", "b", "json"})
}

func TestParseImportsMultilineStringInert(t *testing.T) {
	checkImports(t, "s = \"line\nrequire \\\"ghost\\\"\nend\"\nrequire \"json\"\n", []string{"json"})
	checkImports(t, "s = 'a\nrequire \"ghost\"\n'\nrequire \"json\"\n", []string{"json"})
}

func TestParseImportsInterpolation(t *testing.T) {
	checkImports(t, "require \"x/#{n}\"\n", nil)
	checkImports(t, "s = \"a#{h[\"k\"]}b\"\nrequire \"json\"\n", []string{"json"})
	checkImports(t, "s = \"a#{h[\"k\"]}\nb\"\nrequire \"json\"\n", []string{"json"})
}

func TestParseImportsShiftNotHeredoc(t *testing.T) {
	checkImports(t, "a << b\nrequire \"json\"\n", []string{"json"})
	checkImports(t, "arr << \"x\"\nrequire \"json\"\n", []string{"json"})
}

func TestParseImportsUnterminatedQuoteStopsAtLine(t *testing.T) {
	checkImports(t, "x = ?'\nrequire \"json\"\n", []string{"json"})
}

func TestParseImportsRbSuffix(t *testing.T) {
	checkImports(t, "require \"acme/widget.rb\"\n", []string{"acme/widget"})
}

func TestParseImportsRescueGuards(t *testing.T) {
	for _, c := range []struct {
		src  string
		want []string
	}{
		{"begin\n  require \"oj\"\nrescue LoadError\nend\nrequire \"json\"\n", []string{"json"}},
		{"begin\n  require \"oj\"\nrescue LoadError\n  require \"yajl\"\nend\n", []string{"yajl"}},
		{"def load\n  require \"oj\"\nrescue ::LoadError, NameError => e\n  nil\nend\n", nil},
		{"begin\n  require \"oj\"\nrescue ArgumentError\n  nil\nrescue ScriptError\n  nil\nend\n", nil},
		{"begin\n  require \"oj\"\nrescue LoadError\nelse\n  require \"after\"\nensure\n  require \"always\"\nend\n", []string{"after", "always"}},
		{"begin\n  require \"strict\"\nrescue StandardError\nend\n", []string{"strict"}},
		{"begin\n  require \"bare\"\nrescue => e\nend\n", []string{"bare"}},
		{"require \"modifier\" rescue nil\n", []string{"modifier"}},
		{"begin\n  require \"named\"\nrescue MyLib::Exception\nend\n", []string{"named"}},
	} {
		checkImports(t, c.src, c.want)
	}
}
