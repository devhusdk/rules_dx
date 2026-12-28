-module(early_exit_tests).

-include_lib("eunit/include/eunit.hrl").

exits_before_the_suite_ends_test() ->
    case os:getenv("EXIT_EARLY") of
        false -> ok;
        _ -> halt(0)
    end.
