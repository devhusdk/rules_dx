-module(old_os).

-export([greet/0]).

-spec greet() -> string().
greet() ->
    "hello".
