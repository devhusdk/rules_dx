-module(lint_dirty).

-export([show/1]).

-spec show(term()) -> true.
show(X) -> erlang:display(X).
