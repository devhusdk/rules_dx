-module(dx_no_debug_info_tests).

-include_lib("eunit/include/eunit.hrl").

user_options_drop_debug_info_test() ->
    ?assertEqual(no_abstract_code, abstract_code(dx_no_debug_info)).

defaults_keep_debug_info_test() ->
    ?assertMatch({raw_abstract_v1, _}, abstract_code(?MODULE)).

abstract_code(Module) ->
    {ok, {Module, [{abstract_code, Code}]}} =
        beam_lib:chunks(code:which(Module), [abstract_code]),
    Code.
