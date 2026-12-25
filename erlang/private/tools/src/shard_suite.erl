-module(shard_suite).

-export([filter/4, is_empty/1]).

is_empty(Suite) ->
    try
        {module, Suite} = code:ensure_loaded(Suite),
        not erlang:function_exported(Suite, all, 0) orelse cases(Suite) =:= []
    catch
        _:_ -> false
    end.

filter(Method, Suite, Index, Total) ->
    try cases(Suite) of
        skipped ->
            {ok, ["-suite", atom_to_list(Suite)]};
        Cases when length(Cases) < Total ->
            {error, {fewer_cases_than_shards, length(Cases), Total}};
        Cases ->
            pick(Method, Suite, Cases, Index, Total)
    catch
        throw:Reason -> {error, Reason}
    end.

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
        true -> checked_groups(All, Suite:groups());
        false -> []
    end,
    flatten([entry(Def, Groups) || Def <- All], []).

checked_groups(All, Groups) ->
    Names = [element(1, G) || G <- Groups],
    Referenced = [N || {group, N} <- All] ++ [N || {group, N, _} <- All] ++ [N || {group, N, _, _} <- All],
    case lists:usort(Referenced) -- Names of
        [] -> ok;
        Missing -> throw({groups_missing_from_groups_0, Missing})
    end,
    case length(Names) =:= length(lists:usort(Names)) of
        true -> Groups;
        false -> throw(duplicate_group_names)
    end.

entry({testcase, Name, _}, _) ->
    Name;
entry({group, Name}, Groups) ->
    {Name, _, Members} = lists:keyfind(Name, 1, Groups),
    {Name, [entry(M, Groups) || M <- Members]};
entry({group, Name, _}, Groups) ->
    entry({group, Name}, Groups);
entry({group, Name, _, _}, Groups) ->
    entry({group, Name}, Groups);
entry({Name, _, Members}, Groups) ->
    {Name, [entry(M, Groups) || M <- Members]};
entry(Name, _) ->
    Name.

flatten(Entries, Path) ->
    lists:flatmap(
        fun
            ({Group, Members}) -> flatten(Members, Path ++ [Group]);
            (Name) -> [{Path, Name}]
        end,
        Entries
    ).
