%% SUT of the example: a bounded counter 0..3 as a gen_server.
%% With Bug = true, inc from 2 does nothing (injected fault).
-module(counter_sut).
-behaviour(gen_server).

-export([start/1, stop/0, inc/0, dec/0, read/0]).
-export([init/1, handle_call/3, handle_cast/2]).

-define(MAX, 3).

start(Bug) -> gen_server:start({local, ?MODULE}, ?MODULE, Bug, []).

stop() ->
    case whereis(?MODULE) of
        undefined -> ok;
        _ -> gen_server:stop(?MODULE)
    end.

inc() -> gen_server:call(?MODULE, inc).
dec() -> gen_server:call(?MODULE, dec).
read() -> gen_server:call(?MODULE, read).

init(Bug) -> {ok, #{n => 0, bug => Bug}}.

handle_call(inc, _From, #{n := 2, bug := true} = S) -> {reply, 2, S};
handle_call(inc, _From, #{n := N} = S) -> reply(min(N + 1, ?MAX), S);
handle_call(dec, _From, #{n := N} = S) -> reply(max(N - 1, 0), S);
handle_call(read, _From, #{n := N} = S) -> {reply, N, S}.

handle_cast(_, S) -> {noreply, S}.

reply(N, S) -> {reply, N, S#{n := N}}.
