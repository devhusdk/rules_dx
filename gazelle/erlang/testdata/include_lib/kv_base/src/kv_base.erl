-module(kv_base).
-include("kv_base.hrl").
-export([limit/0]).
limit() -> ?KV_BASE_LIMIT.
