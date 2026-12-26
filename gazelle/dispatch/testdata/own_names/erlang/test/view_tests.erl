-module(view_tests).

-include_lib("eunit/include/eunit.hrl").

title_test() -> ?assertEqual("demo", view:title()).
