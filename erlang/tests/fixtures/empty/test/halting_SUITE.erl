-module(halting_SUITE).

-export([all/0, halts/1, never_runs/1]).

all() ->
    [halts, never_runs].

halts(_Config) ->
    halt(0).

never_runs(_Config) ->
    2 = 1 + 1.
