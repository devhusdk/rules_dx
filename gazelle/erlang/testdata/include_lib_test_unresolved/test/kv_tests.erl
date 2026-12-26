-module(kv_tests).
-include_lib("absent/include/absent.hrl").

limit_test() -> ?ABSENT_LIMIT = kv:limit().
