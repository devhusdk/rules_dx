use super::*;
use dx_manifest_testing::{Change::*, Edit, edits, reads, refuses, survives_broken_input};

const PUBLISHED: &str = r#"rockspec_format = "3.0"
package = "busted"
version = "2.2.0-1"
source = {
  url = "git+https://github.com/lunarmodules/busted.git",
  tag = "v2.2.0"
}
description = {
  summary = "Elegant Lua unit testing",
  detailed = [[
    An elegant, extensible testing "framework".
    Ships with -- a lot.
  ]],
  license = 'MIT <http://opensource.org/licenses/MIT>'
}
--[[ dependencies = {
  "gone"
} ]]
dependencies = {
  'lua >= 5.1', -- interpreter
  'lua_cliargs >= 3.0, < 4',
  "luafilesystem>=1.5.0";
  'dkjson',
  platforms = { windows = { "winapi 1.4" } },
}
build_dependencies = { "luarocks-build-rust == 0.2" }
test_dependencies = {
  "user/luacov",
}
build = {
  type = "builtin",
  modules = {
    ["busted.core"] = "busted/core.lua",
    lfs = { sources = { "a.c" }, defines = { "N=1" } },
  },
}
"#;

#[test]
fn reads_what_a_published_rock_holds() {
    reads(
        &Rockspec,
        PUBLISHED,
        &[
            ("lua_cliargs", ">= 3.0, < 4", "", &[], 21),
            ("luafilesystem", ">=1.5.0", "", &[], 22),
            ("dkjson", "", "", &[], 23),
            ("winapi", "1.4", "", &["platforms = windows"], 24),
            ("luarocks-build-rust", "== 0.2", "build", &[], 26),
            ("user/luacov", "", "dev", &[], 28),
        ],
    );
    reads(&Rockspec, "", &[]);
}

#[test]
fn logic_names_the_line_and_what_to_write() {
    refuses(
        &Rockspec,
        &[
            (
                "package = \"a\"\nlocal v = \"1\"\n",
                Some(2),
                "can't use `local`. Write every field",
            ),
            ("version = v .. \"-1\"\n", Some(1), "`v`"),
            ("version = \"1\" .. \"-1\"\n", Some(1), "`..`"),
            ("source.url = \"x\"\n", Some(1), "`source.url`"),
            ("dependencies = deps\n", Some(1), "`deps`"),
            ("dependencies = \"a\"\n", Some(1), "`\"a\"`"),
            ("dependencies = {\n  a = \"b\"\n}\n", Some(2), "`\"b\"`"),
            ("dependencies = {\n  { \"b\" }\n}\n", Some(2), "`{ \"b\" }`"),
            (
                "dependencies = { \">= 1\" }\n",
                Some(1),
                "`>= 1` names no rock",
            ),
            (
                "dependencies = { platforms = { \"b\" } }\n",
                Some(1),
                "`\"b\"`",
            ),
            (
                "dependencies = {}\ndependencies = {}\n",
                Some(2),
                "a second time",
            ),
            (
                "dependencies = {\n  \"a\"\n",
                Some(1),
                "the `{` is not closed",
            ),
            (
                "dependencies = {\n  \"a\n}\n",
                Some(2),
                "the text is not closed",
            ),
            ("require(\"x\")\n", Some(1), "`require`"),
            ("if x then y = 1 end\n", Some(1), "`if`"),
        ],
    );
}

#[test]
fn edits_keep_everything_else() {
    edits(
        &Rockspec,
        &[
            Edit {
                before: "package = \"a\"\n",
                change: Add("b", ">= 1", ""),
                after: Ok("package = \"a\"\n\ndependencies = {\n  \"b >= 1\",\n}\n"),
            },
            Edit {
                before: "dependencies = {\n   \"lua >= 5.1\"\n}\n",
                change: Add("b", "", ""),
                after: Ok("dependencies = {\n   \"lua >= 5.1\",\n   \"b\"\n}\n"),
            },
            Edit {
                before: "dependencies = { \"lua >= 5.1\" }\r\n",
                change: Add("b", "1.0", ""),
                after: Ok("dependencies = { \"lua >= 5.1\", \"b 1.0\" }\r\n"),
            },
            Edit {
                before: "rockspec_format = \"3.0\"\r\ntest_dependencies = {}\r\n",
                change: Add("b", "1.0", "dev"),
                after: Ok(
                    "rockspec_format = \"3.0\"\r\ntest_dependencies = {\r\n  \"b 1.0\",\r\n}\r\n",
                ),
            },
            Edit {
                before: "dependencies = { 'b >= 1', }\n",
                change: Add("b", ">= 2", ""),
                after: Ok("dependencies = { 'b >= 2', }\n"),
            },
            Edit {
                before: "dependencies = { \"b\", platforms = { unix = { \"b 1\" } } }\n",
                change: Require("b", "2"),
                after: Ok("dependencies = { \"b 2\", platforms = { unix = { \"b 2\" } } }\n"),
            },
            Edit {
                before: "dependencies = {\n  \"b\", -- b\n  \"c\",\n}\ntest_dependencies = { \"b\" }\n",
                change: Remove("b"),
                after: Ok("dependencies = {\n  \"c\",\n}\ntest_dependencies = {  }\n"),
            },
            Edit {
                before: "dependencies = {}\n",
                change: Add("b", "", "dev"),
                after: Err("`test_dependencies` needs `rockspec_format = \"3.0\"`"),
            },
            Edit {
                before: "dependencies = {}\n",
                change: Add("b", "", "docs"),
                after: Err("a rockspec has no group `docs`"),
            },
            Edit {
                before: "dependencies = {}\n",
                change: Add("b c", "", ""),
                after: Err("dx can't write `b c`"),
            },
            Edit {
                before: "dependencies = { \"lua\" }\n",
                change: Remove("lua"),
                after: Err("\"lua\" is not in the manifest"),
            },
        ],
    );
}

#[test]
fn a_new_rockspec_takes_rocks() {
    for (project, name) in [("My App", "my-app"), ("é", "app")] {
        let text = Rockspec::template(project);
        assert!(text.contains(&format!("package = \"{name}\"\n")), "{text}");
        reads(&Rockspec, &text, &[]);
        edits(
            &Rockspec,
            &[Edit {
                before: &text,
                change: Add("b", "", "dev"),
                after: Ok(&format!("{text}\ntest_dependencies = {{\n  \"b\",\n}}\n")),
            }],
        );
    }
}

#[test]
fn broken_input_never_panics() {
    survives_broken_input(&Rockspec, PUBLISHED, "new");
}
