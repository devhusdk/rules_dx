-module(repro_tests).

-include_lib("eunit/include/eunit.hrl").
-include_lib("kernel/include/file.hrl").

archive_entries_carry_the_fixed_time_in_any_time_zone_test() ->
    Escript = filename:join([
        os:getenv("TEST_SRCDIR"),
        os:getenv("TEST_WORKSPACE"),
        "erlang/tests/fixtures/repro/repro_escript_upstream"
    ]),
    {ok, Sections} = escript:extract(Escript, []),
    {ok, Entries} = zip:list_dir(proplists:get_value(archive, Sections)),
    Times = [
        Info#file_info.mtime
     || {zip_file, _Name, Info, _Comment, _Offset, _CompSize} <- Entries
    ],
    ?assertNotEqual([], Times),
    ?assertEqual([{{2010, 1, 1}, {0, 0, 0}}], lists:usort(Times)).
