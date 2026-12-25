package fortran

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func marked(refs []reference) []string {
	var out []string
	for _, ref := range refs {
		if ref.guarded {
			ref.name += "?"
		}
		out = append(out, ref.name)
	}
	return out
}

func TestScan(t *testing.T) {
	for _, tc := range []struct {
		name, src               string
		fixed                   bool
		modules, uses, includes []string
		program                 bool
	}{
		{name: "module", src: "module Greet ! note\nend module Greet\n", modules: []string{"greet"}},
		{name: "byte order mark", src: "\ufeffmodule bom\nend module bom\r\n", modules: []string{"bom"}},
		{name: "program", src: "  PROGRAM calc_test\nEND PROGRAM\n", program: true},
		{
			name: "use forms", src: "use a\nUSE :: B\nuse c, only: f\nuse d; use e\nuse, non_intrinsic :: iso_c_binding\n",
			uses: []string{"a", "b", "c", "d", "e", "iso_c_binding"},
		},
		{name: "intrinsic modules", src: "use, intrinsic :: iso_fortran_env\nuse, intrinsic :: mine\nUSE ISO_C_BINDING\nuse :: ieee_arithmetic\n"},
		{name: "submodule", src: "submodule (Parent) child\nend submodule\nsubmodule(top:middle) leaf\nend submodule\n", uses: []string{"parent", "top"}},
		{name: "module procedures", src: "module procedure p\nend procedure\nmodule function f(x)\nmodule subroutine s\n"},
		{name: "comments", src: "! use a\nx = 1 ! use b\n!use c; use d\n"},
		{name: "strings", src: "print *, 'x; use a', \"it's; use b\"\nprint *, 'don''t; use c'\n"},
		{name: "continued string", src: "s = 'text &\nuse a\n  &; use b'\nuse c\n", uses: []string{"c"}},
		{name: "ampersand in a string", src: "s = 'a & ! b'\nuse c\n", uses: []string{"c"}},
		{name: "continuations", src: "use &\n  ! note\n\n  a\nuse b, & ! note\n  & only: f\nuse long_&\n  &name\n", uses: []string{"a", "b", "long_name"}},
		{name: "variables", src: "user = 1\nuse_count = 2\nmodule_name = 3\nprogram_name = 4\n"},
		{name: "includes", src: "include 'a.inc'\nINCLUDE \"b.inc\"\n#include \"c.h\"\n#include <d.h>\n! include 'e.inc'\ninclude 'a.inc'\n", includes: []string{"a.inc", "c.h", "b.inc"}},
		{name: "macros", src: "#define X \\\nuse a\nuse b\n", uses: []string{"b"}},
		{name: "condition", src: "#ifdef A\nuse a\ninclude 'a.inc'\n#endif\nuse b\n", uses: []string{"a?", "b"}, includes: []string{"a.inc?"}},
		{name: "nested conditions", src: "#if A\n# ifndef B\nuse a\n# endif\nuse b\n#endif\nuse c\n", uses: []string{"a?", "b?", "c"}},
		{name: "every branch of a condition", src: "#if A\nuse a\n#elif B\nuse b\n#else\nuse c\n#endif\nuse d\n", uses: []string{"a?", "b?", "c?", "d"}},
		{name: "statement before a condition", src: "use a\n#ifdef A\n#include \"a.h\"\n#endif\n", uses: []string{"a"}, includes: []string{"a.h?"}},
		{name: "used inside and outside a condition", src: "#ifdef A\nuse a\n#endif\nuse a\n", uses: []string{"a?", "a"}},
		{name: "fixed form condition", fixed: true, src: "#ifdef A\n      use a\n#endif\n      use b\n", uses: []string{"a?", "b"}},
		{
			name: "fixed form", fixed: true,
			src:     "C     use a\nc     use a\n*     use a\n!     use a\n      MODULE Legacy\n   10 use b\n      use\n     & c\n      include 'x.inc'\n",
			modules: []string{"legacy"}, uses: []string{"b", "c"}, includes: []string{"x.inc"},
		},
		{name: "fixed form text ends at column 72", fixed: true, src: "      use a" + "                                                             " + "b\n", uses: []string{"a"}},
		{name: "fixed form tabs", fixed: true, src: "\tuse a\n\tuse\n\t1 b\n", uses: []string{"a", "b"}},
		{name: "fixed form comment between continuations", fixed: true, src: "      use\nC note\n\n     1 a\n", uses: []string{"a"}},
		{name: "fixed form strings", fixed: true, src: "      print *, 'x\n     &; use a'\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := scan([]byte(tc.src), tc.fixed)
			if !slices.Equal(got.modules, tc.modules) || !slices.Equal(marked(got.uses), tc.uses) || !slices.Equal(marked(got.includes), tc.includes) || got.program != tc.program {
				t.Errorf("scan = %+v, want modules %q, uses %q, includes %q, program %v", got, tc.modules, tc.uses, tc.includes, tc.program)
			}
		})
	}
}

func TestReadFactsFollowsIncludes(t *testing.T) {
	dir := t.TempDir()
	fixture.WriteAll(t, dir, map[string]string{
		"a.f90":     "include 'one.inc'\nuse own\n",
		"one.inc":   "module own\nend module own\ninclude 'two.inc'\n",
		"two.inc":   "use far\ninclude 'one.inc'\n",
		"fixed.f":   "      include 'old.inc'\n",
		"old.inc":   "C     use a\n      use b\n",
		"none.f90":  "include 'mpif.h'\n",
		"plain.f90": "module plain\nend module plain\n",
		"guard.F90": "#ifdef A\ninclude 'far.inc'\n#endif\n",
		"far.inc":   "use far\n",
	})
	for name, want := range map[string]struct{ modules, uses, includes []string }{
		"a.f90":     {modules: []string{"own"}, uses: []string{"far"}, includes: []string{"one.inc", "two.inc"}},
		"fixed.f":   {uses: []string{"b"}, includes: []string{"old.inc"}},
		"none.f90":  {includes: []string{"mpif.h"}},
		"guard.F90": {uses: []string{"far?"}, includes: []string{"far.inc?"}},
		"plain.f90": {modules: []string{"plain"}},
	} {
		got, err := readFacts(dir, name)
		if err != nil || !slices.Equal(got.modules, want.modules) || !slices.Equal(marked(got.uses), want.uses) || !slices.Equal(marked(got.includes), want.includes) {
			t.Errorf("readFacts(%s) = %+v, %v, want %+v", name, got, err, want)
		}
	}
}
