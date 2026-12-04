%% Driver of the example: maps idealis actions to counter_sut calls.
%% Started by run.sh with `erl -noshell -s counter_driver main`.
-module(counter_driver).

-export([main/0]).

main() ->
    Bug = os:getenv("IDEALIS_EXAMPLE_BUG") =:= "1",
    %% IDEALIS_EXAMPLE_NOISE=1 makes the callbacks log and print, to check
    %% that none of it reaches the protocol stream on stdout.
    Noise = os:getenv("IDEALIS_EXAMPLE_NOISE") =:= "1",
    Reset = fun() ->
        Noise andalso noise(reset),
        ok = counter_sut:stop(),
        {ok, _} = counter_sut:start(Bug),
        idealis_value:int(counter_sut:read())
    end,
    Step = fun(Action) ->
        Noise andalso noise(step),
        N = case idealis_value:to_native(Action) of
                <<"inc">> -> counter_sut:inc();
                <<"dec">> -> counter_sut:dec();
                <<"read">> -> counter_sut:read()
            end,
        idealis_value:int(N)
    end,
    ok = idealis_driver:run(Reset, Step),
    erlang:halt(0).

noise(Where) ->
    io:format("counter_driver: io:format in ~p~n", [Where]),
    logger:warning("counter_driver: logger:warning in ~p", [Where]),
    spawn(fun() -> io:format("counter_driver: io:format from a process spawned in ~p~n", [Where]) end),
    true.
