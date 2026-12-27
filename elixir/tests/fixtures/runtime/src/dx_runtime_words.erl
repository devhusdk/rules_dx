-module(dx_runtime_words).

-include_lib("dx_runtime_probe/include/dx_runtime_words.hrl").

-export([all/0]).

-spec all() -> [atom()].
all() -> ?WORDS.
