-module(skipped_SUITE).

-export([all/0]).

all() ->
    {skip, "nothing to test here"}.
