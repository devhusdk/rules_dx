-module(hello_words).
-export([trim/1, digest/1]).
-include("hello_words.hrl").
-include_lib("hello/include/hello_words.hrl").
-include_lib("kernel/include/file.hrl").
-include_lib("records/include/records.hrl").

-ifdef(TEST).
-export([check/0]).
check() -> proper:quickcheck(true).
-endif.

trim(Text) -> string:trim(Text, both, ?SPACE).

digest(Text) -> crypto:hash(sha256, thoas:encode(Text)).
