-module(kv_store_server).
-behaviour(gen_server).

-export([start_link/0]).
-export([init/1, handle_call/3, handle_cast/2, handle_info/2]).

-spec start_link() -> gen_server:start_ret().
start_link() ->
    gen_server:start_link({local, ?MODULE}, ?MODULE, [], []).

-spec init([]) -> {ok, map()}.
init([]) ->
    {ok, Limit} = application:get_env(kv_store, max_keys),
    {ok, #{limit => Limit, data => #{}, watchers => []}}.

-spec handle_call(term(), gen_server:from(), map()) -> {reply, term(), map()}.
handle_call({put, Key, Value}, _From, #{limit := Limit, data := Data} = State) ->
    case maps:is_key(Key, Data) orelse map_size(Data) < Limit of
        true ->
            notify(State, {put, Key, Value}),
            {reply, ok, State#{data := Data#{Key => Value}}};
        false ->
            {reply, {error, full}, State}
    end;
handle_call({get, Key}, _From, #{data := Data} = State) ->
    case maps:find(Key, Data) of
        {ok, Value} -> {reply, {ok, Value}, State};
        error -> {reply, {error, not_found}, State}
    end;
handle_call({del, Key}, _From, #{data := Data} = State) ->
    notify(State, {del, Key}),
    {reply, ok, State#{data := maps:remove(Key, Data)}};
handle_call(snapshot, _From, #{data := Data} = State) ->
    {reply, Data, State};
handle_call({watch, Pid}, _From, #{watchers := Watchers} = State) ->
    {reply, ok, State#{watchers := [Pid | Watchers]}}.

-spec handle_cast(term(), map()) -> {noreply, map()}.
handle_cast(_Message, State) ->
    {noreply, State}.

-spec handle_info(term(), map()) -> {noreply, map()}.
handle_info(_Message, State) ->
    {noreply, State}.

notify(#{watchers := Watchers}, Event) ->
    lists:foreach(fun(Pid) -> Pid ! {kv_event, Event} end, Watchers).
