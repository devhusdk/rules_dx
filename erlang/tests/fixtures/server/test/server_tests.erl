-module(server_tests).

-include_lib("eunit/include/eunit.hrl").

-define(PACKAGE, "erlang/tests/fixtures/server").
-define(TIMEOUT_MS, 30000).

runs_until_it_stops_test_() ->
    {timeout, 60, fun() ->
        Server = open(tmp_dir("here"), [], ["a", "b c"]),
        ?assertEqual("configured here a b c", ask(Server)),
        ?assertEqual("configured here a b c", ask(Server)),
        ?assertMatch({_, 0}, finish(Server, "stop"))
    end}.

bazel_run_starts_in_the_package_test_() ->
    {timeout, 60, fun() ->
        Workspace = tmp_dir("workspace"),
        ok = filelib:ensure_path(filename:join(Workspace, ?PACKAGE)),
        Server = open(Workspace, [{"BUILD_WORKSPACE_DIRECTORY", Workspace}], []),
        ?assertEqual("configured server", ask(Server)),
        ?assertMatch({_, 0}, finish(Server, "stop"))
    end}.

a_crash_ends_the_program_with_an_error_test_() ->
    {timeout, 60, fun() ->
        {_, Status} = finish(open(tmp_dir("crash"), [], []), "crash"),
        ?assertNotEqual(0, Status)
    end}.

an_app_that_does_not_start_is_named_test_() ->
    {timeout, 60, fun() ->
        {Output, Status} = collect(open(tmp_dir("refuse"), [], ["refuse"]), ""),
        ?assertNotEqual(
            nomatch, string:find(Output, "Could not start application server: {refused,")
        ),
        ?assertNotEqual(0, Status)
    end}.

tmp_dir(Name) ->
    Dir = filename:join(os:getenv("TEST_TMPDIR"), Name),
    ok = filelib:ensure_path(Dir),
    Dir.

open(Dir, Env, Args) ->
    Program = filename:join([os:getenv("TEST_SRCDIR"), os:getenv("TEST_WORKSPACE"), ?PACKAGE, "run"]),
    open_port({spawn_executable, Program}, [
        exit_status,
        eof,
        stderr_to_stdout,
        {line, 4096},
        {args, Args},
        {cd, Dir},
        {env, [{"ERL_CRASH_DUMP_BYTES", "0"} | Env]}
    ]).

ask(Server) ->
    true = port_command(Server, "ask\n"),
    receive
        {Server, {data, {eol, Line}}} -> string:trim(Line, trailing, "\r")
    after ?TIMEOUT_MS -> error(no_answer)
    end.

finish(Server, Line) ->
    true = port_command(Server, Line ++ "\n"),
    collect(Server, "").

collect(Server, Output) ->
    receive
        {Server, {data, {_, Line}}} -> collect(Server, Output ++ Line ++ "\n");
        {Server, eof} -> {Output, exit_status(Server)}
    after ?TIMEOUT_MS -> error({still_running, Output})
    end.

exit_status(Server) ->
    receive
        {Server, {exit_status, Status}} -> Status
    after ?TIMEOUT_MS -> error(no_exit_status)
    end.
