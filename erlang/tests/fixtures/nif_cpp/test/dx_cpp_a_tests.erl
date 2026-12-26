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

a_port_program_without_a_build_id_keeps_its_profile_name_test_() ->
    {timeout, bazel_timeout(), fun port_program_keeps_its_profile_name/0}.

port_program_keeps_its_profile_name() ->
    {1, 64, _} = dx_cpp_a:probe(),
    Dir = os:getenv("TEST_TMPDIR"),
    Port = open_port({spawn_executable, os:getenv("DX_CPP_PORT")}, [exit_status, {cd, Dir}]),
    ?assertEqual(
        0,
        receive
            {Port, {exit_status, Status}} -> Status
        after bazel_timeout() * 1000 -> timeout
        end
    ),
    ?assertEqual([], filelib:wildcard("*.profraw", Dir)).

a_peer_node_writes_a_profile_for_each_nif_test_() ->
    {timeout, bazel_timeout(), fun peer_node_writes_a_profile_for_each_nif/0}.

peer_node_writes_a_profile_for_each_nif() ->
    {ok, Peer, _} = peer:start_link(#{connection => standard_io, wait_boot => infinity}),
    ?assertMatch({1, 64, _}, peer:call(Peer, dx_cpp_a, probe, [], infinity)),
    ?assertMatch({1, 64, _}, peer:call(Peer, dx_cpp_b, probe, [], infinity)),
    Pid = peer:call(Peer, os, getpid, [], infinity),
    ok = peer:stop(Peer),
    case os:getenv("LLVM_PROFILE_FILE") of
        [_ | _] = Profile ->
            wait_for_profiles(2, "*-" ++ Pid ++ "-*.profraw", filename:dirname(Profile));
        _ ->
            ok
    end.

%% Why: peer:stop/1 returns before the node has exited and written its profiles.
wait_for_profiles(Count, Pattern, Dir) ->
    case length(filelib:wildcard(Pattern, Dir)) of
        Count ->
            ok;
        _ ->
            timer:sleep(20),
            wait_for_profiles(Count, Pattern, Dir)
    end.

%% Why: EUnit ends a test after 5 seconds by default, too short to start a process on a loaded machine.
bazel_timeout() ->
    list_to_integer(os:getenv("TEST_TIMEOUT")).
