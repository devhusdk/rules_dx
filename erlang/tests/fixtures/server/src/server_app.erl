-module(server_app).

-behaviour(application).

-export([start/2, stop/1]).

-spec start(application:start_type(), term()) -> {ok, pid()} | {error, term()}.
start(_Type, _Args) ->
    case init:get_plain_arguments() of
        ["refuse"] -> {error, refused};
        _ -> server_sup:start_link()
    end.

-spec stop(term()) -> ok.
stop(_State) ->
    ok.
