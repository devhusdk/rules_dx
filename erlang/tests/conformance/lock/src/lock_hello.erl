-module(lock_hello).

-export([main/1]).

-spec main([string()]) -> ok.
main(_Args) ->
    ok = application:load(thoas),
    {ok, "Built by an annotation"} = application:get_key(thoas, description),
    {ok, Text} = thoas:decode(<<"\"hello lock\"">>),
    io:format("~s~n", [Text]).
