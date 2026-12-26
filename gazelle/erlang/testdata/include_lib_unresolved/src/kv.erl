-module(kv).
-include_lib("absent/include/absent.hrl").
-export([limit/0]).
limit() -> ?ABSENT_LIMIT.
