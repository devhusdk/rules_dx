package ocaml

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const ppxLock = `{"ecosystem": "opam", "packages": [
	{"name": "lwt_ppx", "provides": ["Ppx_lwt"]},
	{"name": "ppx_deriving", "provides": ["Ppx_deriving"]}]}`

func TestDunePreprocessorsAreRead(t *testing.T) {
	for _, tc := range []struct {
		name, stanza    string
		libraries, args []string
	}{
		{"none", "(library (name shop))", nil, nil},
		{"no preprocessing", "(library (name shop) (preprocess no_preprocessing))", nil, nil},
		{"libraries", "(library (preprocess (pps ppx_deriving.show lwt_ppx)))", []string{"ppx_deriving.show", "lwt_ppx"}, nil},
		{"flags", "(library (preprocess (pps lwt_ppx -no-debug -- -strict on)))", []string{"lwt_ppx"}, []string{"-no-debug", "-strict", "on"}},
		{"a flag dune expands", "(library (preprocess (pps lwt_ppx -- %{read:flags})))", nil, nil},
		{"another action", "(library (preprocess (action (run cppo %{input-file}))))", nil, nil},
		{"per module", "(library (preprocess (per_module ((pps lwt_ppx) cart))))", nil, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			stanzas, err := parseSexps(tc.stanza)
			if err != nil {
				t.Fatal(err)
			}
			got := stanzas[0].ppx()
			if !slices.Equal(got.libraries, tc.libraries) || !slices.Equal(got.args, tc.args) {
				t.Errorf("ppx() = %q, want libraries %q and args %q", got, tc.libraries, tc.args)
			}
		})
	}
}

func TestPreprocessorsFollowTheDuneFile(t *testing.T) {
	const load = `load("@rules_dx//ocaml:defs.bzl", "ocaml_binary", "ocaml_module", "ocaml_ppx")

`
	const cart = `ocaml_module(
    name = "cart",
    src = "cart.ml",
`
	const shop = `ocaml_binary(
    name = "shop",
    main = "shop.ml",
`
	fixture.RerunAt(t, NewLanguage, "", load,
		fixture.Step{
			Write: map[string]string{
				common.LockName(ecosystem): ppxLock,
				"cart.ml":                  "let x = 1\n",
				"shop.ml":                  "let () = ()\n",
				"dune": `(library (name cart) (modules cart) (wrapped false) (preprocess (pps lwt_ppx -- -strict)))
(executable (name shop) (modules shop) (preprocess (pps ppx_deriving.show ppx_deriving.eq)))`,
			},
			Resolved: load + cart + `    ppx = ":lwt_ppx_driver",
    ppx_args = ["-strict"],
    visibility = ["//visibility:public"],
    deps = ["@opam//lwt_ppx"],
)

` + shop + `    ppx = ":ppx_deriving_show_ppx_deriving_eq_driver",
    deps = ["@opam//ppx_deriving"],
)

ocaml_ppx(
    name = "lwt_ppx_driver",
    libraries = ["lwt_ppx"],
    deps = ["@opam//lwt_ppx"],
)

ocaml_ppx(
    name = "ppx_deriving_show_ppx_deriving_eq_driver",
    libraries = [
        "ppx_deriving.show",
        "ppx_deriving.eq",
    ],
    deps = ["@opam//ppx_deriving"],
)
`,
		},
		fixture.Step{
			Write: map[string]string{"dune": "(library (name cart) (modules cart) (wrapped false) (preprocess (pps in_this_repo)))(executable (name shop) (modules shop))"},
			Want:  map[string]string{"cart.ppx": "", "cart.ppx_args": "", "shop.ppx": "", "lwt_ppx_driver": "", "ppx_deriving_show_ppx_deriving_eq_driver": ""},
		},
	)
}

func TestWrittenPreprocessorsStay(t *testing.T) {
	const build = `load("@rules_dx//ocaml:defs.bzl", "ocaml_module", "ocaml_ppx", "ocaml_test")

ocaml_module(
    name = "cart",
    src = "cart.ml",
    ppx = "//tools:rewriter",
    ppx_args = ["-strict"],
)

ocaml_module(
    name = "stock",
    src = "stock.ml",
    ppx = ":async",
    deps = ["@opam//lwt_ppx"],
)

ocaml_ppx(
    name = "async",
    libraries = ["lwt_ppx"],
    deps = ["@opam//lwt_ppx"],
)

ocaml_ppx(
    name = "ppx_deriving_show_driver",
    libraries = ["ppx_deriving.show"],
    deps = ["@opam//ppx_deriving"],
)

ocaml_test(
    name = "strict_check",
    main = "check.ml",
    ppx = ":ppx_deriving_show_driver",
)
`
	files := map[string]string{"cart.ml": "", "stock.ml": "", "check.ml": "", common.LockName(ecosystem): ppxLock}
	for name, dune := range map[string]string{
		"no preprocessor": "(library (name cart) (modules cart) (wrapped false))(library (name stock) (modules stock) (wrapped false) (preprocess (pps lwt_ppx)))",
		"unread file":     "(* -*- tuareg -*- *)",
	} {
		t.Run(name, func(t *testing.T) {
			fixture.RerunAt(t, NewLanguage, "", build,
				fixture.Step{Write: files},
				fixture.Step{Write: map[string]string{"dune": dune}, Want: map[string]string{
					"cart.ppx": `"//tools:rewriter"`, "cart.ppx_args": `["-strict"]`, "stock.ppx": `":async"`, "async.libraries": `["lwt_ppx"]`,
					"strict_check.ppx": `":ppx_deriving_show_driver"`, "ppx_deriving_show_driver": ppxKind,
				}},
			)
		})
	}
}
