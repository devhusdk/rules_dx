-module(coverdata_to_lcov).

-export([convert/2]).

-spec convert(file:filename(), file:filename()) -> ok.
convert(Coverdata, Lcov) ->
    ok = cover:import(Coverdata),
    Sources = sources(os:getenv("COVERDATA_TO_LCOV_SOURCES")),
    Records = lists:map(fun(Module) -> record(Module, Sources) end, cover:imported_modules()),
    ok = file:write_file(Lcov, unicode:characters_to_binary(Records)).

-spec sources(false | file:filename()) -> #{string() => [string()]}.
sources(false) ->
    #{};
sources(Listing) ->
    {ok, Text} = file:read_file(Listing),
    lists:foldl(
        fun(Path, Found) ->
            maps:update_with(
                filename:basename(Path, ".erl"), fun(Paths) -> [Path | Paths] end, [Path], Found
            )
        end,
        #{},
        string:lexemes(unicode:characters_to_list(Text), "\n")
    ).

-spec record(module(), #{string() => [string()]}) -> unicode:chardata().
record(Module, Sources) ->
    case maps:get(atom_to_list(Module), Sources, []) of
        [Source] ->
            {ok, Analysed} = cover:analyse(Module, calls, line),
            Lines = [Line || {{_, N}, _} = Line <- Analysed, N > 0],
            Hit = length([Calls || {_, Calls} <- Lines, Calls > 0]),
            [
                io_lib:format("SF:~ts~n", [Source]),
                [io_lib:format("DA:~B,~B~n", [N, Calls]) || {{_, N}, Calls} <- Lines],
                io_lib:format("LH:~B~nLF:~B~nend_of_record~n", [Hit, length(Lines)])
            ];
        [] ->
            io:format(standard_error, "coverdata_to_lcov: no source file for module ~p~n", [Module]),
            [];
        Several ->
            io:format(
                standard_error,
                "coverdata_to_lcov: module ~p has several source files: ~ts~n",
                [Module, lists:join(", ", lists:sort(Several))]
            ),
            []
    end.
