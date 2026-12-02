%% Driver of the example: maps idealis actions to counter_sut calls.
%% Started by run.sh with `erl -noshell -s counter_driver main`.
-module(counter_driver).

-export([main/0]).

main() ->
    Bug = os:getenv("IDEALIS_EXAMPLE_BUG") =:= "1",
    Reset = fun() ->
        ok = counter_sut:stop(),
        {ok, _} = counter_sut:start(Bug),
        idealis_value:int(counter_sut:read())
    end,
    Step = fun(Action) ->
        N = case idealis_value:to_native(Action) of
                <<"inc">> -> counter_sut:inc();
                <<"dec">> -> counter_sut:dec();
                <<"read">> -> counter_sut:read()
            end,
        idealis_value:int(N)
    end,
    ok = idealis_driver:run(Reset, Step),
    erlang:halt(0).
