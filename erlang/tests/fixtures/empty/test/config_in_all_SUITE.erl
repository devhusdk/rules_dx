-module(config_in_all_SUITE).

-export([all/0, adds/1]).

all() ->
    undefined = ct:get_config(cases),
    [adds].

adds(_Config) ->
    2 = 1 + 1.
