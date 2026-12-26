-module(same_group_name_SUITE).

-export([all/0, groups/0, adds/1, subtracts/1]).

all() ->
    [{group, sums}].

groups() ->
    [{sums, [], [adds]}, {sums, [], [subtracts]}].

adds(_Config) ->
    2 = 1 + 1.

subtracts(_Config) ->
    0 = 1 - 1.
