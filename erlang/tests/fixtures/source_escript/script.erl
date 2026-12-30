-module(script).

-export([main/1]).

-include("script.hrl").

-spec main([string()]) -> ok.
main(_Args) ->
    io:format("~ts~n", [?GREETING]).
