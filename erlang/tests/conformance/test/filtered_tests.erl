-module(filtered_tests).

-include_lib("eunit/include/eunit.hrl").

passing_case_test() ->
    ?assertEqual("hello world", greet:greet("world")).

failing_case_test() ->
    ?assertEqual("goodbye world", greet:greet("world")).
