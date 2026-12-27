#!/usr/bin/env escript

main([Out]) ->
    Beams = filelib:wildcard("*/ebin/*.beam", code:lib_dir()),
    ok = file:write_file(Out, lists:sort([line(filename:split(Beam)) || Beam <- Beams])).

line([Directory, "ebin", Beam]) ->
    [Application, _Version] = string:split(Directory, "-", trailing),
    lists:append([filename:basename(Beam, ".beam"), " ", Application, "\n"]).
