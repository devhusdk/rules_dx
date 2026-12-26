-module(empty_group_SUITE).

-export([all/0, groups/0]).

all() ->
    [{group, empty}].

groups() ->
    [{empty, [], []}].
