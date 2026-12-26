-module(halting_tests).

-include_lib("eunit/include/eunit.hrl").

halts_test() ->
    halt(0).
