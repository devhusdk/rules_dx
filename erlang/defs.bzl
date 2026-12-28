"""Public Erlang API."""

load(
    "//erlang/private:defs.bzl",
    _ErlangAppInfo = "ErlangAppInfo",
    _erlang_app = "erlang_app",
    _erlang_bench = "erlang_bench",
    _erlang_binary = "erlang_binary",
    _erlang_ct_test = "erlang_ct_test",
    _erlang_escript_archive = "erlang_escript_archive",
    _erlang_nif = "erlang_nif",
    _erlang_release = "erlang_release",
    _erlang_test = "erlang_test",
    _erlang_xrl_yrl = "erlang_xrl_yrl",
)
load("//erlang/private:fuzz.bzl", _erlang_fuzz_test = "erlang_fuzz_test")

ErlangAppInfo = _ErlangAppInfo
erlang_fuzz_test = _erlang_fuzz_test
erlang_xrl_yrl = _erlang_xrl_yrl
erlang_nif = _erlang_nif
erlang_release = _erlang_release
erlang_app = _erlang_app
erlang_binary = _erlang_binary
erlang_escript_archive = _erlang_escript_archive
erlang_test = _erlang_test
erlang_ct_test = _erlang_ct_test
erlang_bench = _erlang_bench
