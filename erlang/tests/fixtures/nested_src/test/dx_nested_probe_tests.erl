-module(dx_nested_probe_tests).

-include_lib("eunit/include/eunit.hrl").

doubles_test() ->
    ?assertEqual(4, dx_nested_probe:double(2)).
