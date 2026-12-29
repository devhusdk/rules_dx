package perl

import (
	"reflect"
	"testing"
)

func TestParseImports(t *testing.T) {
	cases := []struct {
		name string
		src  string
		want []string
	}{
		{"use bareword", "use Foo::Bar;\n", []string{"Foo::Bar"}},
		{"use with version and list", "use Foo::Bar 1.2 qw(a b);\n", []string{"Foo::Bar"}},
		{"use version", "use v5.36;\nuse 5.040;\n", nil},
		{"no loads the module", "no Old::Thing;\n", []string{"Old::Thing"}},
		{"require bareword", "require Req::One;\n", []string{"Req::One"}},
		{"require file", "require \"file.pl\";\nrequire $x;\nrequire \"$x/Dir.pm\";\n", nil},
		{"require module file", "require \"Req/One.pm\";\n", []string{"Req::One"}},
		{"use_ok", "BEGIN { use_ok('Foo::Bar', 'baz') }\nrequire_ok \"Foo::Qux\";\nrequire_ok('Foo/Path.pm');\nuse_ok($_);\n", []string{"Foo::Bar", "Foo::Path", "Foo::Qux"}},
		{"mojo test application", "use Test::Mojo;\nmy $a = Test::Mojo->new('LoginApp');\nTest::Mojo->new('My::App', {foo => 'bar'});\nTest::Mojo->new(Quoted => {a => 1});\n", []string{"LoginApp", "My::App", "Quoted", "Test::Mojo"}},
		{"mojo test application of the same file", "package Own;\nuse Test::Mojo;\nTest::Mojo->new('Own');\nTest::Mojo->new(app);\nTest::Mojo->new($path, {a => 'B'});\nOther->new('LoginApp');\n", []string{"Test::Mojo"}},
		{"require version", "require 5.006;\n", nil},
		{"parent qw", "use parent qw(Base::B Base::C);\n", []string{"Base::C", "Base::B", "parent"}},
		{"parent string", "use parent 'Base::A';\n", []string{"Base::A", "parent"}},
		{"parent norequire", "use parent -norequire, 'Base::A';\n", []string{"parent"}},
		{"mojo parent", "use Mojo::Base 'Base::A', -signatures;\n", []string{"Base::A", "Mojo::Base"}},
		{"mojo base", "use Mojo::Base -base;\n", []string{"Mojo::Base"}},
		{"parent of the same file", "package Own;\nuse Mojo::Base -base;\npackage Own::Child;\nuse Mojo::Base 'Own';\nuse base ('Own', 'Base::A');\n", []string{"Base::A", "Mojo::Base", "base"}},
		{"moose", "package Own;\nuse Moose;\nextends 'Base::A', 'Own';\nwith 'Role::A' => { -excludes => 'b' };\nwith qw(Role::B Role::C);\n", []string{"Base::A", "Moose", "Role::A", "Role::B", "Role::C"}},
		{"extends without an object system", "extends('Base::A');\n", nil},
		{"moosex singleton", "use MooseX::Singleton;\nextends 'Base::A';\n", []string{"Base::A", "MooseX::Singleton"}},
		{"mojo role", "use Mojo::Base -role;\nwith 'Role::A';\n", []string{"Mojo::Base", "Role::A"}},
		{"mojo base and role", "use Mojo::Base -base, -role;\nwith 'Role::A';\n", []string{"Mojo::Base", "Role::A"}},
		{"mojo base composes nothing", "use Mojo::Base -base;\nwith 'Role::A';\n", []string{"Mojo::Base"}},
		{"class attributes", "use v5.38;\nclass Own :isa(Base::A 1.0) :does(Role::A) :does(Role::B) { }\n", []string{"Base::A", "Role::A", "Role::B"}},
		{"role attributes", "role Own :does(Role::A);\n", []string{"Role::A"}},
		{"class of the same file", "class Own;\nrole Own::Role {}\nclass Own::Child :isa(Own) :does(Own::Role);\n", nil},
		{"aliased", "use aliased 'Long::A';\nuse aliased 'Long::B' => 'B', qw(new);\nuse aliased qw(Long::C);\n", []string{"Long::A", "Long::B", "Long::C", "aliased"}},
		{"aliased without a module", "use aliased;\n", []string{"aliased"}},
		{"use if", "use if $^O eq 'MSWin32', 'Win::A';\nuse if($x, 'Win::B', 'arg');\nuse if foo('No::A', 'No::B'), \"Win::C\";\nuse if !$y => 'Win::D';\nuse if $x, Win::E => qw(f);\n", []string{"Win::A", "Win::B", "Win::C", "Win::D", "Win::E", "if"}},
		{"use if with parents", "use if $x, parent => 'Base::A';\nuse if $x, aliased => 'Long::A';\n", []string{"Base::A", "Long::A", "aliased", "if", "parent"}},
		{"base list", "use base ('Base::A', \"Base::B\");\n", []string{"Base::A", "Base::B", "base"}},
		{"eval block guard", "eval { require Opt::Mod; 1 };\n", nil},
		{"eval string guard", "eval \"require Str::Mod\";\n", nil},
		{"eval use guard", "eval { require Opt::Mod; 1 } or do { require Fallback::Mod };\n", []string{"Fallback::Mod"}},
		{"begin block", "BEGIN { require Beg::Mod }\n", []string{"Beg::Mod"}},
		{"lazy require in sub", "sub f { require Lazy::Mod; }\n", []string{"Lazy::Mod"}},
		{"heredoc", "print <<EOT;\nuse In::Heredoc;\nEOT\nuse Real::One;\n", []string{"Real::One"}},
		{"pod", "=pod\n\nuse In::Pod;\n\n=cut\nuse Real::One;\n", []string{"Real::One"}},
		{"string", "my $s = \"use In::String;\";\n", nil},
		{"comment", "# use In::Comment;\n", nil},
		{"data section", "use Real::One;\n__END__\nuse After::End;\n", []string{"Real::One"}},
		{"data marker", "use Real::One;\n__DATA__\nuse After::Data;\n", []string{"Real::One"}},
		{"crlf", "use Foo::Bar;\r\nuse Baz;\r\n", []string{"Baz", "Foo::Bar"}},
		{"duplicates", "use Foo;\nuse Foo;\nrequire Foo;\n", []string{"Foo"}},
		{"truncated", "use Foo::Bar;\nuse Baz::Qux;\nsub broken {\n    my $x = (\n", []string{"Baz::Qux", "Foo::Bar"}},
	}
	for _, tc := range cases {
		got := ParseImports([]byte(tc.src))
		want := append([]string(nil), tc.want...)
		sortStrings(want)
		if len(got) == 0 && len(want) == 0 {
			continue
		}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s: ParseImports = %v, want %v", tc.name, got, want)
		}
	}
}

func sortStrings(s []string) {
	for i := range s {
		for j := i + 1; j < len(s); j++ {
			if s[j] < s[i] {
				s[i], s[j] = s[j], s[i]
			}
		}
	}
}
