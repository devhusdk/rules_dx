-module(coverdata_to_lcov).

-export([convert/2]).

-spec convert(file:filename(), file:filename()) -> ok.
convert(Coverdata, Lcov) ->
    ok = cover:import(Coverdata),
    Dirs = string:split(os:getenv("COVERDATA_TO_LCOV_APPS_DIRS", "apps"), ":", all),
    {ok, Cwd} = file:get_cwd(),
    Root = os:getenv("ROOT", Cwd),
    Records = lists:map(fun(Module) -> record(Module, Dirs, Root) end, cover:imported_modules()),
    ok = file:write_file(Lcov, unicode:characters_to_binary(Records)).

-spec record(module(), [string()], string()) -> unicode:chardata().
record(Module, Dirs, Root) ->
    case source(atom_to_list(Module) ++ ".erl", Dirs, Root) of
        {ok, Source} ->
            {ok, Analysed} = cover:analyse(Module, calls, line),
            Lines = [Line || {{_, N}, _} = Line <- Analysed, N > 0],
            Hit = length([Calls || {_, Calls} <- Lines, Calls > 0]),
            [
                io_lib:format("SF:~ts~n", [Source]),
                [io_lib:format("DA:~B,~B~n", [N, Calls]) || {{_, N}, Calls} <- Lines],
                io_lib:format("LH:~B~nLF:~B~nend_of_record~n", [Hit, length(Lines)])
            ];
        not_found ->
            io:format(standard_error, "coverdata_to_lcov: no source file for module ~p~n", [Module]),
            []
    end.

-spec source(string(), [string()], string()) -> {ok, file:filename()} | not_found.
source(_, [], _) ->
    not_found;
source(File, [Dir | Rest], Root) ->
    case filelib:wildcard(filename:join([Dir, "*", "src", File]), Root) of
        [Path] ->
            {ok, Path};
        _ ->
            case
                filelib:wildcard(
                    filename:join(["bazel-out", "*", "bin", Dir, "*", "src", File]), Root
                )
            of
                [Path] ->
                    App = filename:basename(filename:dirname(filename:dirname(Path))),
                    {ok, filename:join(["bazel-bin", Dir, App, "src", File])};
                _ ->
                    source(File, Rest, Root)
            end
    end.
