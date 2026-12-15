-module(kv_user).
-include_lib("kv_base/include/kv_base.hrl").
-include_lib("mapped/include/mapped.hrl").
-include_lib("unknown/include/unknown.hrl").
-include_lib("kv_user/include/kv_user.hrl").
-include_lib("kernel/include/file.hrl").
-export([limit/0]).
limit() -> ?KV_BASE_LIMIT.
