-module(inventory).
-export([main/1]).

main(_) -> stock:count().
