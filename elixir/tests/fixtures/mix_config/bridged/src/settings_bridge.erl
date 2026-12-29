-module(settings_bridge).

-export([compiled/0]).

compiled() ->
    'Elixir.Settings':compiled().
