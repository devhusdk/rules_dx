//! Parsers for the output of web, documentation and data-format quality tools.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

pub mod biome;
pub mod chktex;
pub mod djlint;
pub mod docstrfmt;
pub mod eslint;
pub mod gplint;
pub mod latexindent;
pub mod lychee;
pub mod markdown;
pub mod notebook_outputs;
pub mod prettier;
pub mod remark;
pub mod stylelint;
pub mod taplo;
pub mod tinymist;
pub mod tombi;
pub mod tsc;
pub mod typos;
pub mod typstyle;
pub mod vale;
pub mod xml_check;
pub mod yamlfmt;
pub mod yamllint;
