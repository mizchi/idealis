%% SUT of the concurrent example: a frequency cap as a gen_server.
%% request/0 serves while the count is below the cap and increments it, in one
%% call, so it is atomic. read/0 and write/1 exist to build the racy client in
%% frequency_cap_driver.
-module(frequency_cap_sut).
-behaviour(gen_server).

-export([start/1, stop/0, request/0, read/0, write/1]).
-export([init/1, handle_call/3, handle_cast/2]).

start(Cap) -> gen_server:start({local, ?MODULE}, ?MODULE, Cap, []).

stop() ->
    case whereis(?MODULE) of
        undefined -> ok;
        _ -> gen_server:stop(?MODULE)
    end.

request() -> gen_server:call(?MODULE, request).
read() -> gen_server:call(?MODULE, read).
write(N) -> gen_server:call(?MODULE, {write, N}).

init(Cap) -> {ok, #{n => 0, cap => Cap}}.

handle_call(request, _From, #{n := N, cap := Cap} = S) when N < Cap ->
    {reply, served, S#{n := N + 1}};
handle_call(request, _From, S) -> {reply, rejected, S};
handle_call(read, _From, #{n := N} = S) -> {reply, N, S};
handle_call({write, N}, _From, S) -> {reply, ok, S#{n := N}}.

handle_cast(_, S) -> {noreply, S}.
