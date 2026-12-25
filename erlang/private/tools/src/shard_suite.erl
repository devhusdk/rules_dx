-module(shard_suite).

-export([filter/5, list/1]).

list(Suite) ->
    try
        {module, Suite} = code:ensure_loaded(Suite),
        case erlang:function_exported(Suite, all, 0) of
            true -> cases(Suite);
            false -> []
        end
    catch
        _:Reason -> {error, Reason}
    end.

filter(_, Suite, skipped, _, _) ->
    {ok, ["-suite", atom_to_list(Suite)]};
filter(_, _, {error, Reason}, _, _) ->
    {error, Reason};
filter(_, _, Cases, _, Total) when length(Cases) < Total ->
    {error, {fewer_cases_than_shards, length(Cases), Total}};
filter(Method, Suite, Cases, Index, Total) ->
    pick(Method, Suite, Cases, Index, Total).

pick(group, Suite, Cases, Index, Total) ->
    case by_group(Cases) of
        Groups when length(Groups) =:= Total ->
            {Path, Names} = lists:nth(Index + 1, Groups),
            {ok, args(Suite, [Path], Names)};
        Groups ->
            {error, {group_count_is_not_shard_count, length(Groups), Total}}
    end;
pick('case', Suite, Cases, Index, Total) when length(Cases) =:= Total ->
    {Path, Name} = lists:nth(Index + 1, Cases),
    {ok, args(Suite, [Path], [Name])};
pick('case', _, Cases, _, Total) ->
    {error, {case_count_is_not_shard_count, length(Cases), Total}}.

args(Suite, Paths, Names) ->
    ["-suite", atom_to_list(Suite), "-group"] ++
        [lists:flatten(io_lib:format("~w", [P])) || P <- Paths] ++
        ["-case" | [atom_to_list(N) || N <- Names]].

by_group(Cases) ->
    lists:foldl(
        fun({Path, Name}, Acc) ->
            case lists:keyfind(Path, 1, Acc) of
                {Path, Names} -> lists:keyreplace(Path, 1, Acc, {Path, Names ++ [Name]});
                false -> Acc ++ [{Path, [Name]}]
            end
        end,
        [],
        Cases
    ).

cases(Suite) ->
    case Suite:all() of
        {skip, _} -> skipped;
        All -> cases(Suite, All)
    end.

cases(Suite, All) ->
    Groups = case erlang:function_exported(Suite, groups, 0) of
        true -> Suite:groups();
        false -> []
    end,
    flatten(entries(All, Groups), []).

entries(Defs, Groups) ->
    lists:flatmap(fun(Def) -> entry(Def, Groups) end, Defs).

entry({testcase, Name, _}, _) ->
    [Name];
entry({group, Name}, Groups) ->
    case [Group || Group <- Groups, element(1, Group) =:= Name] of
        [] -> throw({group_missing_from_groups_0, Name});
        Found -> entries(Found, Groups)
    end;
entry({group, Name, _}, Groups) ->
    entry({group, Name}, Groups);
entry({group, Name, _, _}, Groups) ->
    entry({group, Name}, Groups);
entry({Name, _, Members}, Groups) ->
    [{Name, entries(Members, Groups)}];
entry(Name, _) ->
    [Name].

flatten(Entries, Path) ->
    lists:flatmap(
        fun
            ({Group, Members}) -> flatten(Members, Path ++ [Group]);
            (Name) -> [{Path, Name}]
        end,
        Entries
    ).
