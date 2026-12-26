-module(dx_inline).

-export([double/1]).

-ifdef(TEST).
-include_lib("eunit/include/eunit.hrl").
-endif.

-spec double(integer()) -> integer().
double(N) ->
    2 * N.

-ifdef(TEST).
double_test() ->
    ?assertEqual(4, double(2)).
-endif.
