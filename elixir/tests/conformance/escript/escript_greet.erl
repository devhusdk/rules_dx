-module(escript_greet).

-export([greet/0]).

-spec greet() -> string().
greet() ->
    "hello".
