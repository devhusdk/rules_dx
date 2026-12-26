-module(source_escript).

-export([greet/0]).

-spec greet() -> string().
greet() ->
    "hello".
