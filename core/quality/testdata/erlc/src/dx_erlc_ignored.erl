-module(dx_erlc_ignored).

% the plugin needs it
-compile({nowarn_unused_function, hushed/0}).

hushed() ->
    ok.
