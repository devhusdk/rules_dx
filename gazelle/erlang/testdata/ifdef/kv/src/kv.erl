-module(kv).
-export([run/0]).

-ifdef(KV_QUIC).
run() -> quicer:listen(443, []).
-else.
run() -> log().
-endif.

-ifdef(KV_LOG).
log() -> kv_log:run().
-else.
log() -> absent_log:run().
-endif.

-ifdef(TEST).
probe() -> kv_probe:run(), horse:repeat(1, ok).
-endif.
