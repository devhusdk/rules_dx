package php

import (
	"reflect"
	"slices"
	"testing"
)

func TestParse(t *testing.T) {
	cases := []struct {
		name         string
		src          string
		wantDeclares []string
		wantImports  []string
	}{
		{
			"declares in namespace", "<?php\nnamespace App\\Models;\nclass User {}\ninterface I {}\ntrait T {}\nenum E {}\n",
			[]string{`App\Models\E`, `App\Models\I`, `App\Models\T`, `App\Models\User`},
			nil,
		},
		{
			"global declarations", "<?php\nclass A {}\nfunction f() {}\nconst C = 1;\n",
			[]string{"A", "C", "f"},
			nil,
		},
		{
			"namespaced function and const", "<?php\nnamespace N;\nfunction f() {}\nconst C = 1;\n",
			[]string{`N\C`, `N\f`},
			nil,
		},
		{
			"braced namespaces", "<?php\nnamespace A { class X {} }\nnamespace B { class Y extends X {} }\nnamespace { class G {} }\n",
			[]string{`A\X`, `B\Y`, "G"},
			[]string{`B\X`},
		},
		{
			"sequential namespaces", "<?php\nnamespace A;\nclass X {}\nnamespace B;\nclass Y extends X {}\n",
			[]string{`A\X`, `B\Y`},
			[]string{`B\X`},
		},
		{
			"use and alias", "<?php\nnamespace N;\nuse Foo\\Bar as Baz;\nclass C extends Baz {}\n",
			[]string{`N\C`},
			[]string{`Foo\Bar`},
		},
		{
			"use leading backslash", "<?php\nuse \\Lead\\Name;\nnew Name();\n",
			nil,
			[]string{`Lead\Name`},
		},
		{
			"use function and const", "<?php\nnamespace N;\nuse function Foo\\fn1;\nuse const Foo\\C1;\n",
			nil,
			[]string{`Foo\C1`, `Foo\fn1`},
		},
		{
			"group use", "<?php\nuse Foo\\{A, B as BB, C\\D};\nuse function Foo\\{f1, f2};\nuse const Foo\\{K};\nnew BB; new D;\n",
			nil,
			[]string{`Foo\A`, `Foo\B`, `Foo\C\D`, `Foo\K`, `Foo\f1`, `Foo\f2`},
		},
		{
			"relative name resolves against namespace", "<?php\nnamespace App;\n$x = new Sub\\Thing();\n",
			nil,
			[]string{`App\Sub\Thing`},
		},
		{
			"alias qualifies first segment", "<?php\nnamespace App;\nuse Lib\\Http;\n$x = new Http\\Client();\n",
			nil,
			[]string{`Lib\Http`, `Lib\Http\Client`},
		},
		{
			"leading backslash", "<?php\nnamespace App;\n$x = new \\Exception();\n$y = \\Lib\\fn();\n",
			nil,
			[]string{"Exception", `Lib\fn`},
		},
		{
			"namespace keyword", "<?php\nnamespace App;\nnamespace\\helper();\n",
			nil,
			[]string{`App\helper`},
		},
		{
			"self static parent skipped", "<?php\nclass A extends B { function f(self $s): static { new static; new self; return parent::f(); } }\n",
			[]string{"A"},
			[]string{"B"},
		},
		{
			"primitive types skipped", "<?php\nfunction f(int $a, ?string $b, mixed $c, iterable $d): void {}\n",
			[]string{"f"},
			nil,
		},
		{
			"class positions", "<?php\nnamespace N;\nclass A extends B implements I, J {\n use T;\n function f(Typed $a, ?Opt $b, U|V $c): R { $x = S::m(); $y = P::$v; $z = K::CONST; $c = Cl::class; $i = $x instanceof Inst; try {} catch (E1 | E2 $e) {} }\n}\n#[Attr(1)]\nfunction g() {}\n",
			[]string{`N\A`, `N\g`},
			[]string{`N\Attr`, `N\B`, `N\Cl`, `N\E1`, `N\E2`, `N\I`, `N\Inst`, `N\J`, `N\K`, `N\Opt`, `N\P`, `N\R`, `N\S`, `N\T`, `N\Typed`, `N\U`, `N\V`},
		},
		{
			"constant name is not a class", "<?php\n$x = Foo::BAR;\n",
			nil,
			[]string{"Foo"},
		},
		{
			"unqualified function call skipped", "<?php\nnamespace N;\nstrlen('x');\nSOME_CONST;\n",
			nil, nil,
		},
		{
			"strings heredoc comments skipped", "<?php\n// new Comment\n/* new Block */\n$s = 'new Str\\Single'; $t = \"new Str\\Double\";\n$h = <<<EOT\nnew Doc\\Name\nEOT;\n$n = <<<'EOT'\nnew Now\\Name\nEOT;\nrequire 'a/b.php';\ninclude_once __DIR__ . '/c.php';\n",
			nil, nil,
		},
		{
			"inline html skipped", "<?php class A {} ?>\n<html>new Html\\Name</html>\n",
			[]string{"A"},
			nil,
		},
		{
			"conditional declaration not indexed", "<?php\nif (true) { class Cond {} }\nif (!function_exists('f')) { function f() {} }\n",
			nil, nil,
		},
		{
			"method and constants not indexed", "<?php\nclass A { const X = 1; function m() {} }\n",
			[]string{"A"},
			nil,
		},
		{
			"anonymous class", "<?php\n$o = new class extends Base implements Face {};\n",
			nil,
			[]string{"Base", "Face"},
		},
		{
			"syntax error keeps earlier", "<?php\nuse Foo\\Bar;\nclass A {}\nclass { ((\n",
			[]string{"A"},
			[]string{`Foo\Bar`},
		},
		{
			"utf8 bom", "\xef\xbb\xbf<?php\nnamespace N;\nclass A extends B {}\n",
			[]string{`N\A`},
			[]string{`N\B`},
		},
		{
			"modifiers", "<?php\nabstract class A extends B {}\nfinal class C {}\nreadonly class D {}\n",
			[]string{"A", "C", "D"},
			[]string{"B"},
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			gotD, gotI := Parse([]byte(c.src))
			if len(gotD) == 0 {
				gotD = nil
			}
			if len(gotI) == 0 {
				gotI = nil
			}
			if !reflect.DeepEqual(gotD, c.wantDeclares) {
				t.Errorf("declares = %q, want %q", gotD, c.wantDeclares)
			}
			if !reflect.DeepEqual(gotI, c.wantImports) {
				t.Errorf("imports = %q, want %q", gotI, c.wantImports)
			}
		})
	}
}

func TestDeclaresTestCase(t *testing.T) {
	for src, want := range map[string]bool{
		"":                                                false,
		"<?php\nclass A {}\n":                             false,
		"<?php\nclass A extends B {}\n":                   true,
		"<?php\nfinal class A extends B {}\n":             true,
		"<?php\nabstract class A extends B {}\n":          false,
		"<?php\nnamespace N;\nclass A extends B {}\n":     true,
		"<?php\nnamespace N {\nclass A extends B {}\n}\n": true,
		"<?php\nabstract class A extends B {}\nclass C extends A {}\n":        true,
		"<?php\ninterface A extends B {}\n":                                   false,
		"<?php\n$a = new class extends B {};\n":                               false,
		"\xef\xbb\xbf<?php\n#[Group('x')]\nfinal class A extends \\B\\C {}\n": true,
	} {
		if got := parseFile([]byte(src)).testCase; got != want {
			t.Errorf("parseFile(%q).testCase = %t, want %t", src, got, want)
		}
	}
}

func TestParsePestTests(t *testing.T) {
	for src, want := range map[string]bool{
		"<?php\ntest('adds', function () {});\n":                                         true,
		"<?php\nit('adds', fn () => 1)->with([1])->skip();\n":                            true,
		"<?php\ndescribe('sum', function () {});\n":                                      true,
		"<?php\narch()->preset()->php();\n":                                              true,
		"<?php\ntodo('later');\n":                                                        true,
		"<?php\nnamespace N;\n\\test('adds', function () {});\n":                         true,
		"<?php\nnamespace N {\nit('adds', function () {});\n}\n":                         true,
		"<?php\nfunction test() {}\n":                                                    false,
		"<?php\ndataset('n', [1]);\n":                                                    false,
		"<?php\n$case->test('adds');\n":                                                  false,
		"<?php\nSuite::it('adds');\n":                                                    false,
		"<?php\nclass A {\n\tpublic function run(): void {\n\t\ttest('adds');\n\t}\n}\n": false,
	} {
		if got := parseFile([]byte(src)).pest; got != want {
			t.Errorf("parseFile(%q).pest = %t, want %t", src, got, want)
		}
	}
}

func TestPestBootFiles(t *testing.T) {
	for file, want := range map[string]bool{
		"tests/Pest.php":                    true,
		"lib/tests/app/tests/Pest.php":      true,
		"tests/Helpers/Money.php":           true,
		"tests/Datasets/Numbers.php":        true,
		"tests/Feature/Datasets.php":        true,
		"tests/Feature/Pest.php":            false,
		"tests/Feature/Helpers/Money.php":   false,
		"src/Pest.php":                      false,
		"tests/Support/ExampleDataSets.php": false,
	} {
		if got := isPestBootFile(file); got != want {
			t.Errorf("isPestBootFile(%q) = %t, want %t", file, got, want)
		}
	}
}

func TestParseQuotedClasses(t *testing.T) {
	for literal, want := range map[string][]string{
		`'Acme\Http\Client'`:             {`Acme\Http\Client`},
		`'Acme\\Http\\Client'`:           {`Acme\Http\Client`},
		`"\\Acme\\Client"`:               {`Acme\Client`},
		`'Acme\Client::create'`:          {`Acme\Client`},
		`['class' => 'Acme\Client']`:     {`Acme\Client`},
		`'Client'`:                       nil,
		`'Acme\\'`:                       nil,
		`'see Acme\Client'`:              nil,
		`'C:\Acme\Client'`:               nil,
		`"Acme\\$name"`:                  nil,
		`'Acme\Client' . '\Other\Class'`: {`Acme\Client`, `Other\Class`},
	} {
		file := parseFile([]byte("<?php\n$x = " + literal + ";\n"))
		if !slices.Equal(file.quoted, want) || len(file.imports) != 0 {
			t.Errorf("parseFile(%s) quoted %q and imports %q, want %q and none", literal, file.quoted, file.imports, want)
		}
	}
}
