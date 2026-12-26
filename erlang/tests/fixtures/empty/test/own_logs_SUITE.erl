-module(own_logs_SUITE).

-export([all/0, logs_below_a_directory_of_this_test/1]).

all() ->
    [logs_below_a_directory_of_this_test].

logs_below_a_directory_of_this_test(Config) ->
    Logs = filename:split(proplists:get_value(priv_dir, Config)),
    Own = [
        filename:split(os:getenv(Name))
     || Name <- ["TEST_TMPDIR", "TEST_UNDECLARED_OUTPUTS_DIR"]
    ],
    true = lists:any(fun(Dir) -> lists:prefix(Dir, Logs) end, Own).
