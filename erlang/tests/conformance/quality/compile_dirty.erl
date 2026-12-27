-module(compile_dirty).

-export([answer/0]).

-spec answer() -> 42.
answer() ->
    Unused = 41,
    42.
