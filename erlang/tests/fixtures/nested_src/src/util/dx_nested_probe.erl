-module(dx_nested_probe).

-export([double/1]).

-spec double(integer()) -> integer().
double(N) ->
    N * 2.
