-module(server_sup).

-behaviour(supervisor).

-export([init/1, start_link/0]).

-spec start_link() -> {ok, pid()} | {error, term()}.
start_link() ->
    case supervisor:start_link(?MODULE, []) of
        ignore -> {error, ignore};
        Started -> Started
    end.

-spec init([]) -> {ok, {supervisor:sup_flags(), [supervisor:child_spec()]}}.
init([]) ->
    {ok, {#{intensity => 0}, [#{id => server_reader, start => {server_reader, start_link, []}}]}}.
