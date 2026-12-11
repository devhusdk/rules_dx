-module(dx_ct_hooks_cth).

-export([id/1, init/2, pre_init_per_suite/3]).

id(Opts) ->
    proplists:get_value(tag, Opts).

init(_Id, Opts) ->
    {ok, proplists:get_value(tag, Opts)}.

pre_init_per_suite(_Suite, Config, Tag) ->
    {[{Tag, installed} | Config], Tag}.
