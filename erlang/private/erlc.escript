#!/usr/bin/env escript

main(Argv) ->
    {Flags, Srcs} = flags(Argv, []),
    Out = value("out", Flags),
    ok = filelib:ensure_path(Out),
    Env = case values("erl-libs", Flags) of
        [] -> [];
        Libs -> [{"ERL_LIBS", lists:flatten(lists:join(path_separator(), Libs))}]
    end,
    Pre = values("arg", Flags),
    Post = ["-o", Out | values("opt", Flags)],
    Erlc = erts_bin("erlc"),
    {Code, Log} = case first(Srcs) of
        [] ->
            run(Erlc, Env, Pre ++ Post ++ Srcs);
        First ->
            case run(Erlc, Env, Pre ++ Post ++ First) of
                {0, Log1} ->
                    {Code2, Log2} = run(Erlc, Env, Pre ++ ["-pa", Out | Post] ++ Srcs),
                    {Code2, <<Log1/binary, Log2/binary>>};
                Failed ->
                    Failed
            end
    end,
    case value("log", Flags) of
        undefined ->
            io:put_chars(Log),
            halt(Code);
        LogFile ->
            ok = file:write_file(LogFile, Log),
            ok = file:write_file(value("status", Flags), integer_to_list(Code) ++ "\n")
    end.

flags(["--" | Srcs], Acc) ->
    {lists:reverse(Acc), Srcs};
flags(["--" ++ Flag | Rest], Acc) ->
    [Key, Value] = string:split(Flag, "=", leading),
    flags(Rest, [{Key, Value} | Acc]).

value(Key, Flags) ->
    proplists:get_value(Key, Flags).

values(Key, Flags) ->
    [V || {K, V} <- Flags, K =:= Key].

path_separator() ->
    case os:type() of
        {win32, _} -> ";";
        _ -> ":"
    end.

erts_bin(Name) ->
    Exe = case os:type() of
        {win32, _} -> Name ++ ".exe";
        _ -> Name
    end,
    filename:join([code:root_dir(), "bin", Exe]).

first(Srcs) ->
    Erl = [Src || Src <- Srcs, filename:extension(Src) =:= ".erl"],
    Needed = lists:foldl(fun(Src, Acc) -> scan(Src, Acc, #{}) end, #{}, Erl),
    [Src || Src <- Erl, maps:is_key(list_to_atom(filename:basename(Src, ".erl")), Needed)].

scan(File, Needed, Seen) ->
    case file:open(File, [read]) of
        {ok, Fd} ->
            try forms(Fd, filename:dirname(File), 1, Needed, Seen) after file:close(Fd) end;
        {error, _} ->
            Needed
    end.

forms(Fd, Dir, Location, Needed, Seen) ->
    case io:parse_erl_form(Fd, "", Location) of
        {ok, {attribute, _, Name, Value}, Next} ->
            {Needed1, Seen1} = attribute(Name, Value, Dir, Needed, Seen),
            forms(Fd, Dir, Next, Needed1, Seen1);
        {ok, _, Next} ->
            forms(Fd, Dir, Next, Needed, Seen);
        {error, _, Next} ->
            forms(Fd, Dir, Next, Needed, Seen);
        _ ->
            Needed
    end.

attribute(Name, Module, _, Needed, Seen) when Name =:= behaviour; Name =:= behavior ->
    {Needed#{Module => true}, Seen};
attribute(compile, Opts, _, Needed, Seen) ->
    Transforms = [M || {parse_transform, M} <- lists:flatten([Opts])],
    {maps:merge(Needed, maps:from_keys(Transforms, true)), Seen};
attribute(include, Path, Dir, Needed, Seen) when not is_map_key(Path, Seen) ->
    Seen1 = Seen#{Path => true},
    Candidates = [filename:join(Dir, Path), filename:join([Dir, "..", "include", Path])],
    case [C || C <- Candidates, filelib:is_regular(C)] of
        [Found | _] -> {scan(Found, Needed, Seen1), Seen1};
        [] -> {Needed, Seen1}
    end;
attribute(_, _, _, Needed, Seen) ->
    {Needed, Seen}.

run(Exe, Env, Args) ->
    Port = open_port({spawn_executable, Exe}, [
        {args, Args}, {env, Env}, binary, exit_status, hide, stderr_to_stdout
    ]),
    collect(Port, <<>>).

collect(Port, Acc) ->
    receive
        {Port, {data, Data}} -> collect(Port, <<Acc/binary, Data/binary>>);
        {Port, {exit_status, Status}} -> {Status, Acc}
    end.
