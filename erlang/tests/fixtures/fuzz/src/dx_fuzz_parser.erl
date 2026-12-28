-module(dx_fuzz_parser).

-export([parse/1]).

-spec parse(binary()) -> ok.
parse(<<"FUZZ", _Rest/binary>>) ->
    error(planted_bug);
parse(_Data) ->
    ok.
