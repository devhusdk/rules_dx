-module(raising_all_SUITE).

-export([all/0, adds/1]).

all() ->
    error(no_cases).

adds(_Config) ->
    2 = 1 + 1.
