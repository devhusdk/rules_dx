-module(filtered_SUITE).

-export([all/0, passing_case/1, failing_case/1]).

all() ->
    [passing_case, failing_case].

passing_case(_Config) ->
    "hello world" = greet:greet("world").

failing_case(_Config) ->
    "goodbye world" = greet:greet("world").
