-module(kv_user_tests).
-include_lib("eunit/include/eunit.hrl").
-include_lib("kv_user/include/kv_user.hrl").
-include_lib("kv_base/include/kv_base.hrl").
-include_lib("kv_check/include/kv_check.hrl").
-include_lib("unknown/include/unknown.hrl").
-include_lib("test/support/expected.hrl").

limit_test() -> ?KV_CHECK(?EXPECTED_LIMIT, kv_user:limit()).
