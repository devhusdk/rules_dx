-module(dx_cpp_a_tests).

-include_lib("eunit/include/eunit.hrl").

exceptions_are_caught_inside_each_nif_test() ->
    ?assertMatch({1, 64, _}, dx_cpp_a:probe()),
    ?assertMatch({1, 64, _}, dx_cpp_b:probe()).

statics_are_private_to_each_nif_test() ->
    {1, 64, A1} = dx_cpp_a:probe(),
    {1, 64, A2} = dx_cpp_a:probe(),
    ?assertEqual(A1 + 1, A2),
    {1, 64, B1} = dx_cpp_b:probe(),
    ?assert(B1 >= 1).

a_port_program_without_a_build_id_keeps_its_profile_name_test() ->
    {1, 64, _} = dx_cpp_a:probe(),
    Dir = os:getenv("TEST_TMPDIR"),
    Port = open_port({spawn_executable, os:getenv("DX_CPP_PORT")}, [exit_status, {cd, Dir}]),
    ?assertEqual(0, receive {Port, {exit_status, Status}} -> Status end),
    ?assertEqual([], filelib:wildcard("*.profraw", Dir)).

a_peer_node_writes_a_profile_for_each_nif_test() ->
    Options = #{connection => standard_io, args => ["-pa" | code:get_path()]},
    {ok, Peer, _} = peer:start_link(Options),
    ?assertMatch({1, 64, _}, peer:call(Peer, dx_cpp_a, probe, [])),
    ?assertMatch({1, 64, _}, peer:call(Peer, dx_cpp_b, probe, [])),
    Pid = peer:call(Peer, os, getpid, []),
    ok = peer:stop(Peer),
    case {os:type(), os:getenv("LLVM_PROFILE_FILE")} of
        {_, false} -> ok;
        {{_, darwin}, _} -> ok;
        {_, Profile} -> wait_for_profiles(2, "*-" ++ Pid ++ "-*.profraw", filename:dirname(Profile))
    end.

%% Why: peer:stop/1 returns before the node has exited and written its profiles.
%% EUnit ends the test after 5 seconds.
wait_for_profiles(Count, Pattern, Dir) ->
    case length(filelib:wildcard(Pattern, Dir)) of
        Count ->
            ok;
        _ ->
            timer:sleep(20),
            wait_for_profiles(Count, Pattern, Dir)
    end.
