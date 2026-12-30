-module(hello_escript).

-export([main/1]).

-spec main([string()]) -> ok.
main(_Args) ->
    io:format("hello from escript~n").
