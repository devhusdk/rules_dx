-module(hello_app).

-behaviour(application).

-export([start/2, stop/1]).

-spec start(application:start_type(), term()) -> {ok, pid()}.
start(_Type, _Args) ->
    {ok, spawn_link(fun greet/0)}.

-spec stop(term()) -> ok.
stop(_State) ->
    ok.

-spec greet() -> ok.
greet() ->
    ok = io:format("hello from erlang~n"),
    init:stop().
