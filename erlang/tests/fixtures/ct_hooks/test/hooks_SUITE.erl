-module(hooks_SUITE).

-export([all/0, both_hooks_ran/1]).

all() ->
    [both_hooks_ran].

both_hooks_ran(Config) ->
    installed = proplists:get_value(first, Config),
    installed = proplists:get_value(second, Config).
