package dispatch

import (
	"fmt"
	"maps"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func rustTarget(kind, name, attrs string) string {
	return fmt.Sprintf("\n%s(\n    name = %q,\n%s)\n", kind, name, attrs)
}

func rustCrate(name string) string {
	return rustTarget("rust_library", name, fmt.Sprintf("    srcs = [%q],\n", name+".rs"))
}

func unneededRust(kind, name, deps string) string {
	return fmt.Sprintf(`%s %q in pkg/demo/BUILD.bazel lists %s in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`, kind, name, deps)
}

func macroRust(name, deps, library string) string {
	return fmt.Sprintf(`rust_library %q in pkg/demo/BUILD.bazel lists %s in deps, and none of its sources imports it; dx keeps it, because a macro that %s exports may use it. If nothing uses it, remove it; a "# keep" comment on the line ends this notice`, name, deps, library)
}

func unreadMacroRust(name, deps, library string) string {
	return fmt.Sprintf(`rust_library %q in pkg/demo/BUILD.bazel lists %s in deps, and none of its sources imports it; dx keeps it, because %s may export a macro that uses it, and dx cannot read all sources of that library. If nothing uses it, remove it; a "# keep" comment on the line ends this notice`, name, deps, library)
}

func uncheckedRust(kind, name, cause string) []string {
	return []string{fmt.Sprintf(`%s %q in pkg/demo/BUILD.bazel: dx did not check its deps: %s`, kind, name, cause)}
}

func TestDepsOfARustTargetWithItsOwnName(t *testing.T) {
	type files = map[string]string
	const (
		load   = "load(\"@rules_dx//rust:defs.bzl\", \"rust_binary\", \"rust_library\", \"rust_proc_macro\", \"rust_test\")\n"
		core   = "    deps = [\":core\"],\n"
		extra  = "    deps = [\":extra\"],\n"
		both   = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
		ui     = "    srcs = [\"ui.rs\"],\n"
		uses   = "use core_api::Core;\n\npub struct App(pub Core);\n"
		none   = "pub struct App;\n"
		orphan = "pkg/demo/ui.rs: orphan module `gone` declared in pkg/demo/ui.rs: no pkg/demo/gone.rs or pkg/demo/gone/mod.rs; add the source or remove the declaration"
		derive = "use proc_macro::TokenStream;\n\n#[proc_macro_derive(Made)]\npub fn made(_: TokenStream) -> TokenStream {\n    TokenStream::new()\n}\n"
		export = "#[macro_export]\nmacro_rules! make {\n    () => {\n        pub struct Made(pub ::extra::Extra);\n    };\n}\n"
		unit   = "\n#[cfg(test)]\nmod tests {\n    use extra::Extra;\n\n    #[test]\n    fn t() {\n        let _ = Extra;\n    }\n}\n"
	)
	macros := rustTarget("rust_proc_macro", "derive", "    srcs = [\"derive.rs\"],\n")
	provided := rustTarget("rust_library", "core", "    srcs = [\"core.rs\"],\n    crate_name = \"core_api\",\n") + rustCrate("extra")
	sources := files{"core.rs": "pub struct Core;\n", "extra.rs": "pub struct Extra;\n"}
	for _, tc := range []struct {
		name, kind, attrs, source string
		more                      files
		beside                    string
		want, dropped             string
		notices                   []string
		unchecked                 []common.UncheckedFile
	}{
		{name: "a missing dep is added", attrs: ui, source: uses, want: ui + core},
		{name: "a dep named by its path is added", attrs: ui, source: "pub fn f() -> core_api::Core {\n    core_api::Core\n}\n", want: ui + core},
		{name: "an unneeded dep is reported", attrs: ui + both, source: uses, want: ui + both, dropped: ui + core, notices: []string{unneededRust("rust_library", "ui", ":extra")}},
		{name: "a select stays", attrs: ui + "    deps = select({\n        \"//conditions:default\": [\":extra\"],\n    }),\n", source: uses, want: ui + "    deps = select({\n        \"//conditions:default\": [\":extra\"],\n    }) + [\":core\"],\n"},
		{name: "a kept dep stays", attrs: ui + "    deps = [\":extra\"],  # keep\n", source: none, want: ui + "    deps = [\":extra\"],  # keep\n"},
		{name: "deps that are partly unreadable stay", attrs: ui + "    deps = [\":extra\"] + deps_of(\"ui\"),\n", source: none, want: ui + "    deps = [\":extra\"] + deps_of(\"ui\"),\n"},
		{name: "a crate dx knows nothing about stays", attrs: ui + "    deps = [\"@crates//:inventory\"],\n", source: none, want: ui + "    deps = [\"@crates//:inventory\"],\n"},
		{name: "a crate that the deps already list is enough", attrs: ui + "    deps = [\"@crates//:serde_json\"],\n", source: "use serde_json::Value;\n\npub struct App(pub Value);\n", want: ui + "    deps = [\"@crates//:serde_json\"],\n"},
		{
			name: "an import that dx cannot place is a notice", attrs: ui + extra, source: "use gone::Gone;\n\npub struct App(pub Gone);\n", want: ui + extra,
			notices: []string{`rust: //pkg/demo:ui: unresolved import "gone"; add a local crate, Cargo mapping, or exact # gazelle:resolve; or add "# gazelle:dx_ignore_import rust gone" to pkg/demo/BUILD.bazel`},
		},
		{name: "a path whose first part no crate provides is no notice", attrs: ui, source: "pub fn f() {\n    gone::run();\n}\n", want: ui},
		{
			name: "modules are read from the root the rule names", attrs: "    srcs = [\n        \"first.rs\",\n        \"part.rs\",\n    ],\n    crate_root = \"first.rs\",\n",
			source: none, more: files{"first.rs": "mod part;\n", "part.rs": "use crate::gone;\nuse extra::Extra;\n\npub struct P(pub Extra);\n"},
			want: "    srcs = [\n        \"first.rs\",\n        \"part.rs\",\n    ],\n    crate_root = \"first.rs\",\n" + extra,
		},
		{name: "a module that is not listed is a notice", attrs: ui + extra, source: "mod gone;\n", want: ui + extra, notices: uncheckedRust("rust_library", "ui", orphan)},
		{name: "a missing dep beside a module that is not listed is a notice", attrs: ui, source: "mod gone;\n\nuse extra::Extra;\n", want: ui, notices: uncheckedRust("rust_library", "ui", orphan)},
		{name: "a library does not need its test module", attrs: ui, source: "#[cfg(test)]\nmod gone;\n\nuse extra::Extra;\n", want: ui + extra},
		{name: "a library does not need a test module in a test module", attrs: ui, source: "#[cfg(test)]\nmod tests {\n    mod gone;\n}\n\nuse extra::Extra;\n", want: ui + extra},
		{name: "a test needs its test module", kind: "rust_test", attrs: ui, source: "#[cfg(test)]\nmod gone;\n\nuse extra::Extra;\n", want: ui, notices: uncheckedRust("rust_test", "ui", orphan)},
		{name: "a crate root that srcs does not list is a notice", attrs: ui + "    crate_root = \"other.rs\",\n", source: "use extra::Extra;\n", want: ui + "    crate_root = \"other.rs\",\n", notices: uncheckedRust("rust_library", "ui", "the crate root other.rs is missing, or srcs does not list it")},
		{name: "a crate root that is computed is a notice", attrs: ui + "    crate_root = root_of(\"ui\"),\n", source: "use extra::Extra;\n", want: ui + "    crate_root = root_of(\"ui\"),\n", notices: uncheckedRust("rust_library", "ui", "crate_root is not a plain string"), unchecked: []common.UncheckedFile{{Path: "pkg/demo/BUILD.bazel", Reason: "unreadable_target", Rule: `rust_library "ui"`}}},
		{
			name: "sources without a crate root are a notice", attrs: "    srcs = [\n        \"first.rs\",\n        \"part.rs\",\n    ],\n", source: none, more: files{"first.rs": "use extra::Extra;\n", "part.rs": none},
			want: "    srcs = [\n        \"first.rs\",\n        \"part.rs\",\n    ],\n", notices: uncheckedRust("rust_library", "ui", "no file in srcs is the crate root; name it in crate_root"),
		},
		{name: "an included file that is not listed keeps the deps", attrs: ui + extra, source: "include!(\"more.rs\");\n", want: ui + extra},
		{name: "an included file with another ending keeps the deps", attrs: ui + extra, source: "include!(\"more.in\");\n", want: ui + extra},
		{name: "a file that the build makes keeps the deps", attrs: ui + extra, source: "include!(concat!(env!(\"OUT_DIR\"), \"/made.rs\"));\n", want: ui + extra},
		{name: "an include macro of a crate keeps the deps", attrs: ui + extra, source: "tonic::include_proto!(\"shop\");\n", want: ui + "    deps = [\n        \":extra\",\n        \"@rules_dx//rust:tonic\",\n    ],\n"},
		{name: "included text keeps no dep", attrs: ui + extra, source: "pub const TEXT: &str = include_str!(\"more.txt\");\n", want: ui + extra, dropped: ui, notices: []string{unneededRust("rust_library", "ui", ":extra")}},
		{name: "a macro crate in its own attribute keeps the deps", attrs: ui + "    proc_macro_deps = [\":derive\"],\n" + extra, source: none, more: files{"derive.rs": derive}, beside: macros, want: ui + "    proc_macro_deps = [\":derive\"],\n" + extra},
		{name: "a macro crate in deps keeps the deps", attrs: ui + "    deps = [\n        \":derive\",\n        \":extra\",\n    ],\n", source: "use derive::Made;\n\n#[derive(Made)]\npub struct App;\n", more: files{"derive.rs": derive}, beside: macros, want: ui + "    deps = [\n        \":derive\",\n        \":extra\",\n    ],\n"},
		{
			name: "a macro crate behind a library keeps the deps", attrs: ui + "    deps = [\n        \":extra\",\n        \":facade\",\n    ],\n", source: "use facade::Made;\n\n#[derive(Made)]\npub struct App;\n", more: files{"derive.rs": derive, "facade.rs": "pub use derive::Made;\n"},
			beside: macros + rustTarget("rust_library", "facade", "    srcs = [\"facade.rs\"],\n    deps = [\":derive\"],\n"), want: ui + "    deps = [\n        \":extra\",\n        \":facade\",\n    ],\n",
		},
		{
			name: "a library that exports a macro keeps the deps", attrs: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", source: "shared::make!();\n", more: files{"shared.rs": export}, beside: rustCrate("shared"),
			want: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", notices: []string{macroRust("ui", ":extra", "//pkg/demo:shared")},
		},
		{
			name: "a library that exports a macro behind a library keeps the deps", attrs: ui + "    deps = [\n        \":extra\",\n        \":facade\",\n    ],\n", source: "facade::make!();\n",
			more: files{"shared.rs": export, "facade.rs": "pub use shared::make;\n"}, beside: rustCrate("shared") + rustTarget("rust_library", "facade", "    srcs = [\"facade.rs\"],\n    deps = [\":shared\"],\n"),
			want: ui + "    deps = [\n        \":extra\",\n        \":facade\",\n    ],\n", notices: []string{macroRust("ui", ":extra", "//pkg/demo:shared")},
		},
		{
			name: "an unneeded library that exports a macro keeps nothing", attrs: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", source: none, more: files{"shared.rs": export}, beside: rustCrate("shared"),
			want: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", dropped: ui, notices: []string{unneededRust("rust_library", "ui", ":extra, :shared")},
		},
		{
			name: "an exported macro that names no crate keeps no dep", attrs: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", source: "shared::url!();\n", more: files{"shared.rs": "#[macro_export]\nmacro_rules! url {\n    () => {};\n}\n"}, beside: rustCrate("shared"),
			want: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", dropped: ui + "    deps = [\":shared\"],\n", notices: []string{unneededRust("rust_library", "ui", ":extra")},
		},
		{
			name: "a macro that a kept dep exports keeps the deps", attrs: ui + "    deps = [\n        \":core\",\n        \":extra\",\n        \":shared\",\n    ],\n", source: "shared::make!();\n",
			more: files{"shared.rs": export, "extra.rs": "#[macro_export]\nmacro_rules! more {\n    () => {\n        ::core_api::Core\n    };\n}\n\npub struct Extra;\n"}, beside: rustCrate("shared"),
			want: ui + "    deps = [\n        \":core\",\n        \":extra\",\n        \":shared\",\n    ],\n", notices: []string{macroRust("ui", ":core", "//pkg/demo:extra"), macroRust("ui", ":extra", "//pkg/demo:shared")},
		},
		{
			name: "a library with a generated source keeps the deps", attrs: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", source: "shared::make!();\n",
			beside: "\ngenrule(\n    name = \"made\",\n    outs = [\"shared.rs\"],\n    cmd = \"echo > $@\",\n)\n" + rustTarget("rust_library", "shared", "    srcs = [\":made\"],\n"),
			want:   ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", notices: []string{unreadMacroRust("ui", ":extra", "//pkg/demo:shared")},
		},
		{
			name: "a library with a filegroup as its source keeps the deps", attrs: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", source: "shared::make!();\n", more: files{"shared.rs": export},
			beside: "\nfilegroup(\n    name = \"files\",\n    srcs = [\"shared.rs\"],\n)\n" + rustTarget("rust_library", "shared", "    srcs = [\":files\"],\n"),
			want:   ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", notices: []string{unreadMacroRust("ui", ":extra", "//pkg/demo:shared")},
		},
		{
			name: "a library with a macro of its own keeps no dep", attrs: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", source: "pub use shared::S;\n", more: files{"shared.rs": "macro_rules! own {\n    () => {};\n}\nown!();\n\npub struct S;\n"}, beside: rustCrate("shared"),
			want: ui + "    deps = [\n        \":extra\",\n        \":shared\",\n    ],\n", dropped: ui + "    deps = [\":shared\"],\n", notices: []string{unneededRust("rust_library", "ui", ":extra")},
		},
		{
			name: "a crate under another name keeps the deps", attrs: ui + "    aliases = {\":core\": \"renamed\"},\n" + both, source: "use renamed::Core;\n\npub struct App(pub Core);\n",
			want: ui + "    aliases = {\":core\": \"renamed\"},\n" + both,
		},
		{name: "test code adds nothing to a library", attrs: ui, source: none + unit, beside: rustTarget("rust_test", "check", "    crate = \":ui\",\n"+extra), want: ui},
		{name: "a unit test gets the deps of its test code", kind: "rust_test", attrs: "    crate = \":tested\",\n", source: none, more: files{"tested.rs": uses + unit}, beside: rustTarget("rust_library", "tested", "    srcs = [\"tested.rs\"],\n"+core), want: "    crate = \":tested\",\n" + extra},
		{
			name: "a unit test does not repeat the deps of the crate it tests", kind: "rust_test", attrs: "    crate = \":tested\",\n", source: none, more: files{"tested.rs": "pub use extra;\n" + unit},
			beside: rustTarget("rust_library", "tested", "    srcs = [\"tested.rs\"],\n"+extra), want: "    crate = \":tested\",\n",
		},
		{
			name: "an unneeded dep of a unit test is reported", kind: "rust_test", attrs: "    crate = \":tested\",\n" + both, source: none, more: files{"tested.rs": none + unit},
			beside: rustTarget("rust_library", "tested", "    srcs = [\"tested.rs\"],\n"), want: "    crate = \":tested\",\n" + both, dropped: "    crate = \":tested\",\n" + extra,
			notices: []string{unneededRust("rust_test", "ui", ":core")},
		},
		{name: "a test in its own file", kind: "rust_test", attrs: ui, source: "use extra::Extra;\n\n#[test]\nfn t() {\n    let _ = Extra;\n}\n", want: ui + extra},
		{name: "a macro crate reads the compiler's own crate", kind: "rust_proc_macro", attrs: ui, source: "use extra::Extra;\nuse proc_macro::TokenStream;\n\n#[proc_macro]\npub fn noop(input: TokenStream) -> TokenStream {\n    let _ = Extra;\n    input\n}\n", want: ui + extra},
		{name: "a binary", kind: "rust_binary", attrs: ui, source: "fn main() {\n    let _ = extra::Extra;\n}\n", want: ui + extra},
		{
			name: "a dep that closes a cycle is not added", attrs: ui, source: "use back::Back;\n\npub struct App(pub Back);\n", more: files{"back.rs": "use ui::App;\n\npub struct Back(pub App);\n"},
			beside: rustTarget("rust_library", "back", "    srcs = [\"back.rs\"],\n    deps = [\":ui\"],\n"), want: ui,
			notices: []string{"//pkg/demo:ui needs //pkg/demo:back, but //pkg/demo:back already depends on //pkg/demo:ui, so dx did not add it: Bazel allows no dependency cycle; put the sources of both in one target, or move what both need to a third"},
		},
		{
			name: "two crates with one name are a notice", attrs: ui, source: "use twin::T;\n\npub struct App(pub T);\n", more: files{"a.rs": "pub struct T;\n", "b.rs": "pub struct T;\n"},
			beside: rustTarget("rust_library", "one", "    srcs = [\"a.rs\"],\n    crate_name = \"twin\",\n") + rustTarget("rust_library", "two", "    srcs = [\"b.rs\"],\n    crate_name = \"twin\",\n"), want: ui,
			notices: []string{`rust: //pkg/demo:ui: ambiguous import "twin" resolves to [//pkg/demo:one, //pkg/demo:two]; add "# gazelle:resolve rust twin <label>" to pkg/demo/BUILD.bazel`},
		},
	} {
		for _, drop := range []bool{false, true} {
			t.Run(fmt.Sprintf("%s, drop %t", tc.name, drop), func(t *testing.T) {
				want, notices := tc.want, tc.notices
				if drop {
					t.Setenv(common.EnvDropDeps, "1")
					if tc.dropped != "" {
						want, notices = tc.dropped, nil
					}
				}
				kind := tc.kind
				if kind == "" {
					kind = "rust_library"
				}
				write := maps.Clone(sources)
				write["ui.rs"] = tc.source
				maps.Copy(write, tc.more)
				build := load + provided + tc.beside
				fixture.Rerun(t, composedByName()["rust"], build+rustTarget(kind, "ui", tc.attrs), fixture.Step{
					Write:     write,
					Resolved:  build + rustTarget(kind, "ui", want),
					Notices:   notices,
					Unchecked: tc.unchecked,
				})
			})
		}
	}
}

func TestADroppedLibraryWithAMacroKeepsNoDep(t *testing.T) {
	const deps = "    deps = [\n        \":extra\",\n        \":facade\",\n    ],\n"
	build := func(ui, facade string) string {
		return "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n" + rustTarget("rust_library", "ui", "    srcs = [\"ui.rs\"],\n"+ui) +
			rustTarget("rust_library", "facade", "    srcs = [\"facade.rs\"],\n"+facade) + rustCrate("shared") + rustCrate("extra")
	}
	t.Setenv(common.EnvDropDeps, "1")
	fixture.Rerun(t, composedByName()["rust"], build(deps, "    deps = [\":shared\"],\n"), fixture.Step{
		Write: map[string]string{
			"ui.rs":     "pub use facade::Facade;\n",
			"facade.rs": "pub struct Facade;\n",
			"shared.rs": "#[macro_export]\nmacro_rules! make {\n    () => {\n        ::extra::Extra\n    };\n}\n",
			"extra.rs":  "pub struct Extra;\n",
		},
		Resolved: build("    deps = [\":facade\"],\n", ""),
	})
}

func TestARustTargetOfAnotherProjectKeepsItsDeps(t *testing.T) {
	build := "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\nload(\"@rules_rust//rust:defs.bzl\", \"rust_binary\")\n" +
		rustCrate("extra") + rustTarget("rust_binary", "tool", "    srcs = [\"tool.rs\"],\n    deps = [\":gone\"],\n")
	t.Setenv(common.EnvDropDeps, "1")
	fixture.Rerun(t, composedByName()["rust"], build, fixture.Step{
		Write:    map[string]string{"extra.rs": "pub struct Extra;\n", "tool.rs": "use extra::Extra;\n\nfn main() {\n    let _ = Extra;\n}\n"},
		Resolved: build,
	})
}

func TestARustTargetOfAWrapperMacroIsKeptUpToDate(t *testing.T) {
	build := "load(\"//tools:defs.bzl\", \"our_library\")\n\n# gazelle:map_kind rust_library our_library //tools:defs.bzl\n" +
		rustTarget("our_library", "extra", "    srcs = [\"extra.rs\"],\n")
	fixture.Rerun(t, composedByName()["rust"], build+rustTarget("our_library", "ui", "    srcs = [\"ui.rs\"],\n"), fixture.Step{
		Write:    map[string]string{"extra.rs": "pub struct Extra;\n", "ui.rs": "pub use extra::Extra;\n"},
		Resolved: build + rustTarget("our_library", "ui", "    srcs = [\"ui.rs\"],\n    deps = [\":extra\"],\n"),
	})
}

func TestDepsOfARustTargetInACargoPackage(t *testing.T) {
	const (
		manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\nautobins = false\n\n[dependencies]\nserde = \"1\"\nshort = { package = \"long-name\", version = \"1\" }\n\n[target.'cfg(windows)'.dependencies]\nwinapi = \"1\"\n"
		module   = "crates = use_extension(\"@rules_rust//crate_universe:extension.bzl\", \"crate\")\ncrates.from_cargo(\n    name = \"crates\",\n    cargo_lockfile = \"//pkg/demo:Cargo.lock\",\n    manifests = [\"//pkg/demo:Cargo.toml\"],\n)\nuse_repo(crates, \"crates\")\n"
		tool     = "    srcs = [\"tool.rs\"],\n"
		serde    = "    deps = [\"@crates//:serde\"],\n"
		all      = "    deps = all_crate_deps(normal = True),\n"
	)
	unplaced := func(name, hint string) []string {
		return []string{fmt.Sprintf(`rust: //pkg/demo:tool: unresolved import %q; %s; add a local crate, Cargo mapping, or exact # gazelle:resolve; or add "# gazelle:dx_ignore_import rust %s" to pkg/demo/BUILD.bazel`, name, hint, name)}
	}
	for _, tc := range []struct {
		name, attrs, source, want string
		notices                   []string
	}{
		{name: "a crate from the manifest is added", attrs: tool, source: "use serde::Serialize;\n\nfn main() {}\n", want: tool + serde},
		{name: "a crate named by its path is added", attrs: tool, source: "fn main() {\n    serde::run();\n}\n", want: tool + serde},
		{name: "the crates of a call are enough", attrs: tool + all, source: "use serde::Serialize;\n\nfn main() {}\n", want: tool + all},
		{name: "a renamed crate is a notice", attrs: tool, source: "use short::S;\n\nfn main() {}\n", want: tool, notices: unplaced("short", "Cargo.toml renames long-name to it, so list the crate in deps and the name in aliases")},
		{name: "a crate for some platforms is a notice", attrs: tool, source: "use winapi::W;\n\nfn main() {}\n", want: tool, notices: unplaced("winapi", "Cargo.toml needs it only on some platforms, so add it to deps in a select()")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := "load(\"@crates//pkg/demo:data.bzl\", \"all_crate_deps\")\nload(\"@rules_dx//rust:defs.bzl\", \"rust_binary\")\n"
			fixture.Rerun(t, composedByName()["rust"], build+rustTarget("rust_binary", "tool", tc.attrs), fixture.Step{
				Write:    map[string]string{"../../MODULE.bazel": module, "Cargo.toml": manifest, "tool.rs": tc.source},
				Resolved: build + rustTarget("rust_binary", "tool", tc.want),
				Notices:  tc.notices,
			})
		})
	}
}

func TestAGeneratedRustTargetFollowsATurnedImport(t *testing.T) {
	type files = map[string]string
	const (
		load  = "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n"
		onUI  = "    deps = [\":ui\"],\n"
		onApp = "    deps = [\":app\"],\n"
		none  = "pub struct Model;\n"
		uses  = "use app::Model;\n\npub struct App(pub Model);\n"
		cycle = "//app:ui needs //app, but //app already depends on //app:ui, so dx did not add it: Bazel allows no dependency cycle; put the sources of both in one target, or move what both need to a third"
		cargo = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"
	)
	build := func(app, ui string) string {
		return load + rustTarget("rust_library", "app", "    srcs = [\"src/lib.rs\"],\n    visibility = [\"//visibility:public\"],\n"+app) +
			rustTarget("rust_library", "ui", "    srcs = [\"ui.rs\"],\n"+ui)
	}
	for _, tc := range []struct {
		name, app, ui, first, second, wantApp, wantUI string
		more                                          files
		notices                                       []string
	}{
		{name: "from ui to app", app: none, ui: uses, first: onUI, wantUI: onApp},
		{name: "from app to ui", app: "use ui::App;\n\npub struct Model(pub App);\n", ui: "pub struct App;\n", wantApp: onUI},
		{name: "both ways", app: "use ui::App;\n\npub struct Model(pub App);\n", ui: uses, wantApp: onUI, notices: []string{cycle}},
		{name: "a kept dep blocks the turn", app: none, ui: uses, first: "    deps = [\":ui\"],  # keep\n", wantApp: "    deps = [\":ui\"],  # keep\n", notices: []string{cycle}},
		{name: "a dep that a Cargo package keeps blocks the turn", app: none, ui: uses, more: files{"Cargo.toml": cargo}, first: onUI, wantApp: onUI, notices: []string{cycle}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			sources := files{"src/lib.rs": tc.app, "ui.rs": tc.ui}
			maps.Copy(sources, tc.more)
			checkOneRun(t, "rust", sources, build(tc.first, tc.second), build(tc.wantApp, tc.wantUI), tc.notices...)
		})
	}
}
