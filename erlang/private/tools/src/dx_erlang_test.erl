-module(dx_erlang_test).

-export([main/1]).

main(["list", Suite, Dir, Out]) ->
    ok = io:setopts(standard_io, [{encoding, latin1}]),
    true = code:add_patha(Dir),
    ok = file:write_file(Out, term_to_binary(shard_suite:list(list_to_atom(Suite))));
main([Mode | Argv]) ->
    ok = io:setopts(standard_io, [{encoding, latin1}]),
    Flags = [flag(Arg) || Arg <- Argv],
    Root = filename:join(os:getenv("TEST_SRCDIR"), os:getenv("TEST_WORKSPACE")),
    setup(Mode, Flags),
    Tests = tests(Mode, Root, Flags),
    case Tests of
        stopped ->
            halt(stopped("Common Test"));
        [] ->
            io:format("~s contains no tests. Add one, or remove the target.~n", [target()]),
            halt(1);
        _ ->
            halt(run(Mode, Root, Tests, Flags))
    end.

flag("--" ++ Flag) ->
    case string:split(Flag, "=", leading) of
        [Key, Value] -> {Key, Value};
        [Key] -> {Key, true}
    end.

value(Key, Flags) ->
    proplists:get_value(Key, Flags).

values(Key, Flags) ->
    [V || {K, V} <- Flags, K =:= Key].

setup(Mode, Flags) ->
    case os:type() of
        {win32, _} -> ok;
        _ -> os:putenv("HOME", os:getenv("TEST_TMPDIR"))
    end,
    case values("erl_lib", Flags) of
        [] -> ok;
        Roots -> os:putenv("ERL_LIBS", join_application_roots(Roots))
    end,
    lists:foreach(
        fun(Env) ->
            [Name, Value] = string:split(Env, "=", leading),
            os:putenv(Name, expand(Value))
        end,
        values("env", Flags)
    ),
    case {Mode, os:getenv("TEST_SHARD_STATUS_FILE")} of
        {"ct", Status} when Status =/= false -> ok = file:write_file(Status, <<>>);
        _ -> ok
    end.

join_application_roots(Roots) ->
    Separator = case os:type() of
        {win32, _} -> ";";
        _ -> ":"
    end,
    lists:flatten(lists:join(Separator, [filename:nativename(runfile(Root)) || Root <- Roots])).

runfile(Path) ->
    filename:join(os:getenv("TEST_SRCDIR"), Path).

expand(Text) ->
    lists:flatten(expand_chars(Text)).

expand_chars([]) ->
    [];
expand_chars("${" ++ Rest) ->
    {Name, [$} | Tail]} = lists:splitwith(fun(C) -> C =/= $} end, Rest),
    [os:getenv(Name, "") | expand_chars(Tail)];
expand_chars([$$ | Rest]) ->
    case lists:splitwith(fun is_name_char/1, Rest) of
        {[], Tail} -> [$$ | expand_chars(Tail)];
        {Name, Tail} -> [os:getenv(Name, "") | expand_chars(Tail)]
    end;
expand_chars([C | Rest]) ->
    [C | expand_chars(Rest)].

is_name_char(C) ->
    (C >= $a andalso C =< $z) orelse (C >= $A andalso C =< $Z) orelse
        (C >= $0 andalso C =< $9) orelse C =:= $_.

package_dir(Root, Flags) ->
    case value("package", Flags) of
        undefined -> Root;
        Package -> filename:join(Root, Package)
    end.

covering(Flags) ->
    value("coverage", Flags) =:= true andalso os:getenv("COVERAGE", "") =/= "".

cover_dirs(Flags) ->
    [runfile(Dir) || Dir <- values("cover_dir", Flags)].

pa_args(Flags) ->
    lists:append([["-pa", Dir] || Dir <- values("pa", Flags)]).

tests("ct", Root, Flags) ->
    Out = filename:join(os:getenv("TEST_TMPDIR"), "cases." ++ os:getpid()),
    Dir = filename:join(package_dir(Root, Flags), "test"),
    _ = spawn_tool("escript", ".", [escript:script_name(), "list", value("suite", Flags), Dir, Out]),
    case file:read_file(Out) of
        {ok, Cases} ->
            ok = file:delete(Out),
            binary_to_term(Cases);
        {error, enoent} ->
            stopped
    end;
tests("eunit", Root, Flags) ->
    Dirs = [filename:join(package_dir(Root, Flags), Dir) || Dir <- values("pa", Flags)] ++ app_dirs(Flags),
    [Module || Module <- values("module", Flags), has_tests(Module, Dirs)].

app_dirs(Flags) ->
    [filename:join(runfile(Lib), Dir) || Lib <- values("erl_lib", Flags), Dir <- filelib:wildcard("*/ebin", runfile(Lib))].

has_tests(Module, Dirs) ->
    case beam(Module, Dirs) of
        false -> true;
        Beam -> exports_test(Beam) orelse exports_test(beam(Module ++ "_tests", Dirs))
    end.

beam(Module, Dirs) ->
    case file:path_open(Dirs, Module ++ ".beam", [read]) of
        {ok, File, Path} ->
            ok = file:close(File),
            Path;
        {error, enoent} ->
            false
    end.

exports_test(false) ->
    false;
exports_test(Beam) ->
    {ok, {_, [{exports, Exports}]}} = beam_lib:chunks(Beam, [exports]),
    lists:any(fun({Name, Arity}) -> Arity =:= 0 andalso is_test_name(atom_to_list(Name)) end, Exports).

is_test_name(Name) ->
    lists:suffix("_test", Name) orelse lists:suffix("_test_", Name).

run("ct", Root, Cases, Flags) ->
    Suite = value("suite", Flags),
    case filter(Suite, Cases, Flags) of
        skip ->
            0;
        Filter ->
            Logdir = os:getenv("TEST_UNDECLARED_OUTPUTS_DIR"),
            ok = filelib:ensure_path(Logdir),
            case with_logdir(Logdir, fun(Dir) -> ct_run(Root, Filter, Dir, Flags) end) of
                0 -> finish(suite_status(Logdir), Flags);
                Status -> Status
            end
    end;
run("eunit", Root, _, Flags) ->
    Done = filename:join(os:getenv("TEST_TMPDIR"), "done." ++ os:getpid()),
    Mods = lists:join(",", [io_lib:write_atom(list_to_atom(M)) || M <- values("module", Flags)]),
    Run = ["case eunit:test([", Mods, "],[", value("opts", Flags), "]) of ok -> ok; error -> halt(2) end, "],
    End = ["ok = file:write_file(", io_lib:write_string(Done), ", []), halt()."],
    Expr = case covering(Flags) of
        true ->
            Dirs = lists:join(",", [io_lib:write_string(D) || D <- cover_dirs(Flags)]),
            [
                "[case cover:compile_beam_directory(D) of {error, _} -> halt(1); _ -> ok end || D <- [",
                Dirs,
                "]], ",
                Run,
                "cover:export(",
                io_lib:write_string(coverage_file(".coverdata")),
                "), ",
                End
            ];
        false ->
            [Run, End]
    end,
    Args = ["+A1", "-noinput", "-boot", "no_dot_erlang"] ++ pa_args(Flags) ++
        values("arg", Flags) ++ ["-eval", lists:flatten(Expr)],
    Status = spawn_tool("erl", package_dir(Root, Flags), Args),
    case {Status, file:delete(Done)} of
        {0, {error, enoent}} -> stopped("EUnit");
        _ -> finish(Status, Flags)
    end.

filter(Suite, Cases, Flags) ->
    Sharding = os:getenv("TEST_SHARD_STATUS_FILE") =/= false,
    Index = list_to_integer(os:getenv("TEST_SHARD_INDEX", "0")),
    case os:getenv("FOCUS") of
        false when Sharding ->
            Total = list_to_integer(os:getenv("TEST_TOTAL_SHARDS")),
            Method = list_to_atom(value("sharding", Flags)),
            case shard_suite:filter(Method, list_to_atom(Suite), Cases, Index, Total) of
                {ok, Args} ->
                    Args;
                {error, Reason} ->
                    io:format(standard_error, "cannot shard ~s: ~p~n", [Suite, Reason]),
                    halt(1)
            end;
        false ->
            ["-suite", Suite];
        Focus when Sharding andalso Index =/= 0 ->
            io:format("Skipping shard ~B as FOCUS is set: ~s~n", [Index, Focus]),
            skip;
        Focus ->
            ["-suite", Suite | string:lexemes(Focus, " \t")]
    end.

with_logdir(Logdir, Fun) ->
    case os:type() of
        {win32, _} ->
            Link = filename:join(os:getenv("TEST_TMPDIR"), "ct." ++ os:getpid()),
            ok = make_junction(Link, Logdir),
            try
                Fun(Link)
            after
                ok = file:del_dir(Link)
            end;
        _ ->
            Fun(Logdir)
    end.

make_junction(Link, Target) ->
    Cmd = filename:join([os:getenv("SystemRoot", "C:/Windows"), "System32", "cmd.exe"]),
    Quoted = [["\"", filename:nativename(Path), "\""] || Path <- [Cmd, Link, Target]],
    Line = lists:flatten(io_lib:format("~ts /d /c mklink /J ~ts ~ts", Quoted)),
    Port = open_port({spawn, Line}, [exit_status, hide, stderr_to_stdout]),
    case output(Port, []) of
        {0, _} -> ok;
        {Status, Text} -> {error, {Status, Line, string:trim(Text)}}
    end.

output(Port, Read) ->
    receive
        {Port, {data, Data}} ->
            output(Port, [Read, Data]);
        {Port, {exit_status, Status}} ->
            {Status, lists:flatten(Read)}
    end.

ct_run(Root, Filter, Logdir, Flags) ->
    App = value("cover_app", Flags),
    Cover = case covering(Flags) of
        true ->
            Spec = filename:join(os:getenv("TEST_UNDECLARED_OUTPUTS_DIR"), "ct.cover.spec"),
            Terms = [
                {incl_app, list_to_atom(App), details},
                {incl_dirs, cover_dirs(Flags)},
                {export, coverage_file(".coverdata")}
            ],
            ok = file:write_file(Spec, [io_lib:format("~tp.~n", [T]) || T <- Terms]),
            ["-cover", Spec];
        false ->
            []
    end,
    Node = case value("sname", Flags) of
        undefined -> [];
        Sname -> ["-hidden", "-sname", Sname]
    end,
    Args = ["-no_auto_compile", "-noinput"] ++ Filter ++ ["-dir", "test"] ++ pa_args(Flags) ++
        ["-logdir", Logdir] ++ Node ++ Cover ++ values("arg", Flags),
    spawn_tool("ct_run", package_dir(Root, Flags), Args).

suite_status(Logdir) ->
    Logs = [read_log(filename:join(Logdir, Log)) || Log <- filelib:wildcard("ct_run.*/*/run.*/suite.log", Logdir)],
    case {lists:any(fun has_suite_error/1, Logs), Logs =/= [] andalso lists:all(fun is_finished/1, Logs)} of
        {true, _} ->
            io:format("~s has a suite that Common Test cannot run. Fix the error above.~n", [target()]),
            1;
        {false, false} ->
            stopped("Common Test");
        {false, true} ->
            0
    end.

stopped(Framework) ->
    io:format("~s stopped before ~s finished. Remove calls such as halt/1 from the tests.~n", [target(), Framework]),
    1.

target() ->
    os:getenv("TEST_TARGET", "The target").

read_log(Path) ->
    {ok, Text} = file:read_file(Path),
    Text.

has_suite_error(Log) ->
    re:run(Log, "^=case +ct_framework:error_in_suite", [multiline]) =/= nomatch.

is_finished(Log) ->
    re:run(Log, "^=finished ", [multiline]) =/= nomatch.

coverage_file(Extension) ->
    filename:join(os:getenv("COVERAGE_DIR"), "erlang" ++ Extension).

finish(0, Flags) ->
    case covering(Flags) of
        true ->
            coverdata_to_lcov:convert(coverage_file(".coverdata"), coverage_file(".dat")),
            0;
        false ->
            0
    end;
finish(Status, _) ->
    Status.

spawn_tool(Name, Dir, Args) ->
    Exe = case os:type() of
        {win32, _} -> Name ++ ".exe";
        _ -> Name
    end,
    Path = filename:join([code:root_dir(), "bin", Exe]),
    io:format("+ ~ts~n", [lists:join(" ", [Name | Args])]),
    Port = open_port({spawn_executable, Path}, [
        {args, Args}, {cd, Dir}, binary, exit_status, hide, stderr_to_stdout
    ]),
    collect(Port).

collect(Port) ->
    receive
        {Port, {data, Data}} ->
            ok = file:write(standard_io, Data),
            collect(Port);
        {Port, {exit_status, Status}} ->
            Status
    end.
