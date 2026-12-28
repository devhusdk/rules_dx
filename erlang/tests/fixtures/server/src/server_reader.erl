-module(server_reader).

-export([start_link/0]).

-spec start_link() -> {ok, pid()}.
start_link() ->
    {ok, spawn_link(fun answer/0)}.

answer() ->
    case io:get_line("") of
        "ask\n" ->
            ok = io:format("~ts~n", [lists:join(" ", words())]),
            answer();
        "crash\n" ->
            exit(crashed);
        _ ->
            init:stop()
    end.

words() ->
    {ok, Word} = application:get_env(server, word),
    {ok, Dir} = file:get_cwd(),
    [Word, filename:basename(Dir) | init:get_plain_arguments()].
