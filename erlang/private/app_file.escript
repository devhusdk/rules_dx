#!/usr/bin/env escript

main(Argv) ->
    Flags = [flag(Arg) || Arg <- Argv],
    Base = case proplists:get_value(src, Flags) of
        undefined ->
            [];
        Src ->
            {ok, [{application, _, Props}]} = file:consult(Src),
            Props
    end,
    Modules = [list_to_atom(M) || {module, M} <- Flags],
    Props1 = lists:foldl(
        fun
            (modules, Acc) -> store({modules, Modules}, Acc);
            ({terms, Terms}, Acc) -> lists:foldl(fun store/2, Acc, Terms);
            (_, Acc) -> Acc
        end,
        Base,
        Flags
    ),
    App = {application, list_to_atom(proplists:get_value(name, Flags)), Props1},
    Text = io_lib:format("~tp.~n", [App]),
    ok = file:write_file(proplists:get_value(out, Flags), unicode:characters_to_binary(Text)).

flag("--modules") ->
    modules;
flag("--terms=" ++ Text) ->
    {ok, Tokens, _} = erl_scan:string("[" ++ Text ++ "]."),
    {ok, Terms} = erl_parse:parse_term(Tokens),
    {terms, Terms};
flag("--" ++ Flag) ->
    [Key, Value] = string:split(Flag, "=", leading),
    {list_to_atom(Key), Value}.

store({applications, Apps}, Props) ->
    Merged = case lists:keyfind(applications, 1, Props) of
        {applications, Listed} -> Listed ++ [App || App <- Apps, not lists:member(App, Listed)];
        false -> Apps
    end,
    lists:keystore(applications, 1, Props, {applications, Merged});
store({Key, _} = Term, Props) ->
    lists:keystore(Key, 1, Props, Term).
