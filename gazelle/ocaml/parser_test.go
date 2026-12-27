package ocaml

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func TestReferences(t *testing.T) {
	for _, tc := range []struct {
		name, source       string
		required, optional []string
	}{
		{"value", "let x = Greet.hello 1", []string{"Greet"}, nil},
		{"nested path", "let x = Lib.Inner.hello", []string{"Lib"}, nil},
		{"type", "type t = Greet.t list", []string{"Greet"}, nil},
		{"constructor", "let x = Greet.Some_case 1\nlet y = Plain 2", []string{"Greet"}, nil},
		{"pattern", "let f = function Greet.A -> 1 | { Shape.w; _ } -> w", []string{"Greet", "Shape"}, nil},
		{"open", "open Greet", []string{"Greet"}, nil},
		{"include", "include Greet", []string{"Greet"}, nil},
		{"alias", "module G = Greet\nlet x = G.hello", []string{"Greet"}, nil},
		{"functor application", "module M = Lib.Make (Arg_module)\nlet x = M.y", []string{"Arg_module", "Lib"}, nil},
		{"functor parameter", "module F (X : Sig.S) = struct let y = X.y end", []string{"Sig"}, nil},
		{"local module", "module M = struct let y = 1 end\nlet x = M.y", nil, nil},
		{"module used before its binding", "let x = M.y\nmodule M = struct end", []string{"M"}, nil},
		{"recursive modules", "module rec A : S.T = struct let x = B.y end\nand B : S.T = struct let y = A.x end", []string{"S"}, nil},
		{"let module ends", "let f () = let module M = Greet in M.x\nlet y = M.x", []string{"Greet", "M"}, nil},
		{"unpacked module", "let f (module M : Sig.S) = M.x", []string{"Sig"}, nil},
		{"comment", "(* Gone.x (* open Gone *) *)\nlet x = 1", nil, nil},
		{"string", "let x = \"Gone.x\"\nlet y = {|open Gone|}\nlet c = 'A'", nil, nil},
		{"behind an open", "open Greet\nlet x = Inner.y", []string{"Greet"}, []string{"Inner"}},
		{"before an open", "let x = Inner.y\nopen Greet\nlet z = Inner.y", []string{"Greet", "Inner"}, nil},
		{"local open", "let x = Greet.(Inner.y)\nlet z = Other.y", []string{"Greet", "Other"}, []string{"Inner"}},
		{"open of a stdlib module", "open Format\nlet x = Args.empty\nlet z = Other.y", []string{"Format", "Other"}, nil},
		{"open of a local module", "open Greet\nmodule Key = struct module Bail = Flag (struct end) end\nopen Key\nlet x = Bail.y", []string{"Greet"}, []string{"Flag"}},
		{"local open of a local module", "open Greet\nmodule Key = struct module Bail = struct end end\nlet f () = let open Key in Bail.y", []string{"Greet"}, nil},
		{"open of a local module that lacks the name", "module Key = struct module Bail = struct end end\nopen Key\nlet x = Other.y", []string{"Other"}, nil},
		{"open of a local module that includes another", "module Key = struct include Greet end\nopen Key\nlet x = Other.y", []string{"Greet"}, []string{"Other"}},
		{"open of a local module behind a signature", "module Key : Sig.S = struct end\nopen Key\nlet x = Other.y", []string{"Sig"}, []string{"Other"}},
		{"open inside a local module", "module Key = struct module Bail = struct module Deep = struct end end end\nopen Key.Bail\nlet x = Deep.y", nil, []string{"Deep"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			checkReferences(t, ParseImplementation([]byte(tc.source+"\n"), Prelude{}), tc.required, tc.optional)
		})
	}
}

func TestPreludeReferences(t *testing.T) {
	for _, tc := range []struct {
		name               string
		prelude            Prelude
		required, optional []string
	}{
		{"none", Prelude{}, []string{"Args", "Other"}, nil},
		{"module", Prelude{Modules: []string{"Greet.Inner"}}, []string{"Greet"}, []string{"Args", "Other"}},
		{"stdlib module", Prelude{Modules: []string{"Format"}}, []string{"Format", "Other"}, nil},
		{"target", Prelude{Targets: true}, nil, []string{"Args", "Other"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			checkReferences(t, ParseImplementation([]byte("let x = Args.empty Other.y\n"), tc.prelude), tc.required, tc.optional)
			checkReferences(t, ParseInterface([]byte("val x : Args.t -> Other.t\n"), tc.prelude), tc.required, tc.optional)
		})
	}
}

func TestInterfaceReferences(t *testing.T) {
	refs := ParseInterface([]byte("open Greet\nmodule M : Sig.S\nval x : Shape.t -> M.t\nmodule type T = module type of Impl\n"), Prelude{})
	checkReferences(t, refs, []string{"Greet"}, []string{"Impl", "Shape", "Sig"})
}

func checkReferences(t *testing.T, refs []common.ImportRef, required, optional []string) {
	t.Helper()
	got := map[bool][]string{}
	for _, ref := range refs {
		got[ref.Optional] = append(got[ref.Optional], ref.Root)
	}
	if !slices.Equal(got[false], required) {
		t.Errorf("required = %q, want %q", got[false], required)
	}
	if !slices.Equal(got[true], optional) {
		t.Errorf("optional = %q, want %q", got[true], optional)
	}
}

func TestInterfaceModulesListsTheTopLevel(t *testing.T) {
	got := InterfaceModules([]byte("module B : sig module Deep : sig end end\nval x : int\nmodule A (X : S) : T\nmodule type S = sig end\n"))
	if want := []string{"A", "B"}; !slices.Equal(got, want) {
		t.Errorf("modules = %q, want %q", got, want)
	}
}
