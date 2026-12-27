-module(hello_words).
-export([trim/1]).
-include("hello_words.hrl").

trim(Text) -> string:trim(Text, both, ?SPACE).
