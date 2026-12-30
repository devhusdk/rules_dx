#!/usr/bin/env escript

-include_lib("kernel/include/file.hrl").

main(Argv) ->
    Flags = [flag(Arg) || Arg <- Argv],
    Headers = [term(Header) || {"header", Header} <- Flags],
    Given = [list_to_tuple(string:split(Entry, "=", leading)) || {"entry", Entry} <- Flags],
    Sources = [Src || {"source", Src} <- Flags],
    Includes = lists:usort([filename:dirname(Src) || {_, Src} <- Given, filename:extension(Src) =:= ".hrl"]),
    Entries = lists:append([entries(Dest, Src) || {Dest, Src} <- Given]) ++ [compile_source(Src, Includes) || Src <- Sources],
    Dests = [Dest || {Dest, _} <- Entries],
    case Dests -- lists:usort(Dests) of
        [] ->
            ok;
        Duplicates ->
            io:format(standard_error, "duplicate escript entries: ~p~n", [lists:usort(Duplicates)]),
            halt(1)
    end,
    Mtime = {{2010, 1, 1}, {0, 0, 0}},
    Archive = [
        {Dest, Bin, #file_info{
            size = byte_size(Bin), type = regular, access = read_write,
            atime = Mtime, mtime = Mtime, ctime = Mtime, mode = 8#100644, links = 1,
            major_device = 0, minor_device = 0, inode = 0, uid = 0, gid = 0
        }}
     || {Dest, Bin} <- lists:sort(Entries)
    ],
    Out = proplists:get_value("out", Flags),
    ok = escript:create(Out, Headers ++ [{archive, Archive, [{extra, []}]}]).

flag("--" ++ Flag) ->
    [Key, Value] = string:split(Flag, "=", leading),
    {Key, Value}.

term(Text) ->
    {ok, Tokens, _} = erl_scan:string(Text ++ "."),
    {ok, Term} = erl_parse:parse_term(Tokens),
    Term.

entries(Dest, Src) ->
    case filelib:is_dir(Src) of
        true ->
            filelib:fold_files(
                Src,
                "",
                true,
                fun(Path, Acc) -> [{Dest ++ "/" ++ string:prefix(Path, Src ++ "/"), read(Path)} | Acc] end,
                []
            );
        false ->
            [{Dest, read(Src)}]
    end.

compile_source(Src, Includes) ->
    Options = [binary, deterministic, report_errors, report_warnings, warnings_as_errors] ++ [{i, Dir} || Dir <- Includes],
    case compile:file(Src, Options) of
        {ok, Module, Bin} ->
            {atom_to_list(Module) ++ ".beam", Bin};
        error ->
            halt(1)
    end.

read(Path) ->
    {ok, Bin} = file:read_file(Path),
    Bin.
