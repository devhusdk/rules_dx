-module(missing_group_SUITE).

-export([all/0, groups/0, adds/1]).

all() ->
    [{group, sums}].

groups() ->
    [{sums, [], [adds, {group, absent}]}].

adds(_Config) ->
    2 = 1 + 1.
