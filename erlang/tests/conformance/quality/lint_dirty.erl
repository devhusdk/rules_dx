-module(lint_dirty).

-export([show/1]).

-spec show(term()) -> ok.
show(X) -> io:format("~p~n", [X]).
