-module(dx_ct_hooks_cth).

-export([id/1, init/2, pre_init_per_suite/3]).

-spec id([term()]) -> term().
id(Opts) ->
    proplists:get_value(tag, Opts).

-spec init(term(), [term()]) -> {ok, term()}.
init(_Id, Opts) ->
    {ok, proplists:get_value(tag, Opts)}.

-spec pre_init_per_suite(module(), [term()], term()) -> {[term(), ...], term()}.
pre_init_per_suite(_Suite, Config, Tag) ->
    {[{Tag, installed} | Config], Tag}.
