-module(empty_tests).

-include_lib("eunit/include/eunit.hrl").

-export([greeting/0]).

greeting() ->
    greet:greet("world").
