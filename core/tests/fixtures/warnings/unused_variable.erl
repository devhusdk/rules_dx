-module(unused_variable).
-export([answer/0]).

answer() ->
    Unused = 1,
    42.
