%% Concurrent driver of crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json
%% (cap = 2). Started by run.sh with `erl -noshell -s frequency_cap_driver main`.
%% IDEALIS_EXAMPLE_RACE=1 plants a race: request reads the count, waits a
%% little, then writes count + 1 in a separate call (check-then-act with a lost
%% update), so concurrent requests can all be served.
-module(frequency_cap_driver).

-export([main/0]).

-define(CAP, 2).

main() ->
    Race = os:getenv("IDEALIS_EXAMPLE_RACE") =:= "1",
    Reset = fun() ->
        ok = frequency_cap_sut:stop(),
        {ok, _} = frequency_cap_sut:start(?CAP),
        idealis_value:int(frequency_cap_sut:read())
    end,
    Step = fun(Action) ->
        case idealis_value:to_native(Action) of
            <<"request">> -> idealis_value:string(atom_to_binary(request(Race)));
            <<"read">> -> idealis_value:int(frequency_cap_sut:read())
        end
    end,
    Run = fun(Processes, _Case) -> idealis_driver:run_processes(Processes, Step) end,
    ok = idealis_driver:run(Reset, Step, #{run => Run}),
    erlang:halt(0).

request(false) -> frequency_cap_sut:request();
request(true) ->
    case frequency_cap_sut:read() of
        N when N >= ?CAP -> rejected;
        N ->
            timer:sleep(2), % widen the check-then-act window
            ok = frequency_cap_sut:write(N + 1),
            served
    end.
