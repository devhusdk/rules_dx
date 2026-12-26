-module(view).

-export([title/0]).

title() -> model:name().
