#!/usr/bin/env escript
main([Dialyzer, Out | Args]) ->
    ensure_home(),
    Port = open_port({spawn_executable, filename:absname(Dialyzer)},
                     [{args, Args ++ ["--output_plt", Out]}, exit_status, binary, stderr_to_stdout, hide]),
    case collect(Port, []) of
        {Status, _Log} when Status =:= 0; Status =:= 2 ->
            fix(Out);
        {_Status, Log} ->
            io:format(standard_error, "~s", [Log]),
            halt(1)
    end.

ensure_home() ->
    case os:getenv("HOME") of
        false ->
            Home = case os:getenv("USERPROFILE") of
                       false -> os:getenv("TMPDIR", "/tmp");
                       Profile -> Profile
                   end,
            true = os:putenv("HOME", Home);
        _ -> ok
    end.

collect(Port, Acc) ->
    receive
        {Port, {data, Data}} -> collect(Port, [Acc, Data]);
        {Port, {exit_status, Status}} -> {Status, Acc}
    end.

fix(Out) ->
    {ok, Bin} = file:read_file(Out),
    Root = code:root_dir(),
    {ok, Cwd} = file:get_cwd(),
    Plt = binary_to_term(Bin),
    case {element(1, Plt), tuple_size(Plt)} of
        {file_plt, 10} ->
            Files = [{relocate(File, Root, Cwd), Md5} || {File, Md5} <- element(3, Plt)],
            Tables = lists:foldl(fun(I, Acc) -> setelement(I, Acc, canonical(element(I, Acc))) end,
                                 setelement(3, Plt, Files), [4, 5, 6, 7, 9]),
            Fixed = setelement(10, Tables, []),
            ok = file:write_file(Out, term_to_binary(Fixed, [compressed, deterministic]));
        Other ->
            io:format(standard_error, "unsupported PLT layout: ~p~n", [Other]),
            halt(1)
    end.

canonical(Dict) when element(1, Dict) =:= dict ->
    walk(Dict).

walk({dict, _, _, _, _, _, _, _, _} = Dict) ->
    dict:from_list(lists:sort([{K, walk(V)} || {K, V} <- dict:to_list(Dict)]));
walk([{subtype, _, _} | _] = Constraints) -> lists:sort([walk(C) || C <- Constraints]);
walk([H | T]) -> [walk(H) | walk(T)];
walk(Tuple) when is_tuple(Tuple) -> list_to_tuple([walk(E) || E <- tuple_to_list(Tuple)]);
walk(Other) -> Other.

relocate(File, Root, Cwd) ->
    case string:prefix(File, Root) of
        nomatch ->
            case string:prefix(File, Cwd) of
                nomatch -> File;
                Rest -> "/dx_execroot" ++ Rest
            end;
        Rest ->
            "/dx_otp" ++ Rest
    end.
