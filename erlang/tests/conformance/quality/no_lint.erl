-module(no_lint).

-export([greet/0]).

-spec greet() -> string().
greet() ->
    "hello".
