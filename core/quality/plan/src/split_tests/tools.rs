use super::fixtures::Tool;

pub(super) const TYPOS: Tool = Tool {
    class: "text",
    file: "a.txt",
    id: "typos",
};

pub(super) const FORTITUDE: Tool = Tool {
    class: "fortran",
    file: "a.f90",
    id: "fortitude",
};

pub(super) const TAPLO: Tool = Tool {
    class: "toml",
    file: "a.toml",
    id: "taplo",
};

pub(super) const RUFF: Tool = Tool {
    class: "python",
    file: "a/x.py",
    id: "ruff",
};

pub(super) const ACTIONLINT: Tool = Tool {
    class: "yaml",
    file: ".github/workflows/ci.yml",
    id: "actionlint",
};

pub(super) const ZIZMOR: Tool = Tool {
    class: "yaml",
    file: ".github/workflows/ci.yml",
    id: "zizmor",
};

pub(super) const DEADNIX: Tool = Tool {
    class: "nix",
    file: "a.nix",
    id: "deadnix",
};

pub(super) const SELENE: Tool = Tool {
    class: "lua",
    file: "a.lua",
    id: "selene",
};

pub(super) const NOTEBOOK_OUTPUTS: Tool = Tool {
    class: "jupyter",
    file: "n.ipynb",
    id: "notebook_outputs",
};

pub(super) const SORBET: Tool = Tool {
    class: "ruby",
    file: "lib/a.rb",
    id: "sorbet",
};

pub(super) const TY: Tool = Tool {
    class: "python",
    file: "app/a.py",
    id: "ty",
};

pub(super) const TY_NOTEBOOK: &str = "{\"cells\": [{\"cell_type\": \"code\", \"execution_count\": null, \"metadata\": {}, \"outputs\": [], \"source\": [\"x = 1\"]}], \"metadata\": {\"language_info\": {\"name\": \"python\"}}, \"nbformat\": 4, \"nbformat_minor\": 5}\n";

pub(super) const MISSPELLING: &str = concat!("t", "eh");

pub(super) const FSHARPLINT: Tool = Tool {
    class: "fsharp",
    file: "src/a.fs",
    id: "fsharplint",
};

pub(super) const FSHARPLINT_CONTEXT: &str = r#"{"assembly":"a_test","defines":["DEBUG"],"langversion":"8.0","refs":["dx-fsharplint/ref/0-lib.dll"],"sources":["src/a.fs"]}"#;

pub(super) const BUF: Tool = Tool {
    class: "protobuf",
    file: "api/a.proto",
    id: "buf",
};

pub(super) const CUE: Tool = Tool {
    class: "cue",
    file: "pkg/a.cue",
    id: "cue",
};
