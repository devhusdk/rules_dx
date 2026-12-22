-module(dx_dialyzer_dirty).

-export([answer/0, drop/1]).

-spec answer() -> atom().
answer() -> 42.

-spec drop(file:name_all()) -> ok.
drop(Path) ->
    file:delete(Path),
    ok.
