# Include Another App's Headers

`-include_lib("kv_base/include/kv_base.hrl")` adds `kv_base`'s `erlang_app` to
`deps`, which puts its headers on the erlc include path. An app
that no rule defines resolves through `# gazelle:resolve erlang app:<name>`;
one with neither stays out of `deps`.
