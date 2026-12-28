-module(dx_dialyzer_ignored).

-export([hushed/0]).

% the plugin needs it
-dialyzer({nowarn_function, hushed/0}).

-spec hushed() -> atom().
hushed() -> 42.
