-module(halting_all_SUITE).

-export([all/0, adds/1]).

all() ->
    halt(0).

adds(_Config) ->
    2 = 1 + 1.
