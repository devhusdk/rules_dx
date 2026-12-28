-module(parse_fuzz).

-export([fuzz_one_input/1]).

-spec fuzz_one_input(binary()) -> ok.
fuzz_one_input(Data) ->
    dx_fuzz_parser:parse(Data).
