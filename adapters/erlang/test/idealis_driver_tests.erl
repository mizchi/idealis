-module(idealis_driver_tests).
-include_lib("eunit/include/eunit.hrl").

%% Runs the loop over scripted lines and returns the decoded responses.
script(Lines, Reset, Step) -> script(Lines, Reset, Step, #{}).

script(Lines, Reset, Step, Opts) ->
    Q = ets:new(q, [public]),
    ets:insert(Q, {in, Lines}),
    ets:insert(Q, {out, []}),
    Read = fun() ->
        case ets:lookup(Q, in) of
            [{in, []}] -> eof;
            [{in, [H | T]}] -> ets:insert(Q, {in, T}), {ok, H}
        end
    end,
    Write = fun(Data) ->
        [{out, Out}] = ets:lookup(Q, out),
        ets:insert(Q, {out, [iolist_to_binary(Data) | Out]})
    end,
    ok = idealis_driver:run(Reset, Step, Opts#{read => Read, write => Write, log => false}),
    [{out, Out}] = ets:lookup(Q, out),
    ets:delete(Q),
    [begin
         ?assertMatch(<<_/binary>>, L),
         ?assertEqual($\n, binary:last(L)),
         ?assertEqual(nomatch, binary:match(binary:part(L, 0, byte_size(L) - 1), <<"\n">>)),
         json:decode(L)
     end || L <- lists:reverse(Out)].

counter() ->
    Self = make_ref(),
    Reset = fun() -> put(Self, 0), idealis_value:int(0) end,
    Step = fun(Action) ->
        N = get(Self),
        New = case idealis_value:to_native(Action) of
                  <<"inc">> -> N + 1;
                  <<"dec">> -> N - 1;
                  <<"read">> -> N;
                  <<"boom">> -> error(boom)
              end,
        put(Self, New),
        idealis_value:int(New)
    end,
    {Reset, Step}.

act(Case, Index, Name) ->
    iolist_to_binary(["{\"op\":\"step\",\"case\":", integer_to_list(Case), ",\"index\":",
                      integer_to_list(Index),
                      ",\"action\":{\"type\":\"string\",\"value\":\"", Name, "\"}}\n"]).

int(N) -> #{<<"type">> => <<"int">>, <<"value">> => integer_to_binary(N)}.

session_test() ->
    {Reset, Step} = counter(),
    Responses = script([
        <<"{\"op\":\"hello\",\"protocol\":\"idealis.stdio-driver\",\"version\":1,\"model\":\"m\"}\n">>,
        <<"{\"op\":\"reset\",\"case\":0}\n">>,
        act(0, 0, "inc"),
        act(0, 1, "inc"),
        <<"{\"op\":\"end\",\"case\":0,\"extra\":true}\n">>,
        <<"{\"op\":\"reset\",\"case\":1}\n">>,
        act(1, 0, "read"),
        <<"{\"op\":\"teleport\"}\n">>,
        act(1, 1, "boom"),
        <<"not json\n">>,
        <<"{\"op\":\"bye\"}\n">>
    ], Reset, Step),
    ?assertMatch([#{<<"ok">> := true, <<"version">> := 1},
                  #{<<"ok">> := true, <<"observation">> := _},
                  #{<<"ok">> := true}, #{<<"ok">> := true},
                  #{<<"ok">> := true},
                  #{<<"ok">> := true}, #{<<"ok">> := true},
                  #{<<"ok">> := false, <<"error">> := <<"unknown op: teleport">>},
                  #{<<"ok">> := false, <<"error">> := <<"error:boom">>},
                  #{<<"ok">> := false, <<"error">> := <<_/binary>>},
                  #{<<"ok">> := true}], Responses),
    Observations = [O || #{<<"observation">> := O} <- Responses],
    ?assertEqual([int(0), int(1), int(2), int(0), int(0)], Observations).

eof_without_bye_test() ->
    {Reset, Step} = counter(),
    ?assertEqual([], script([], Reset, Step)),
    ?assertMatch([#{<<"ok">> := true}], script([<<"{\"op\":\"reset\",\"case\":0}">>], Reset, Step)).

crash_in_reset_and_invalid_observation_test() ->
    Reset = fun() -> throw(no_db) end,
    Step = fun(_) -> 1.5 end,
    ?assertMatch([#{<<"ok">> := false, <<"error">> := <<"throw:no_db">>},
                  #{<<"ok">> := false}],
                 script([<<"{\"op\":\"reset\",\"case\":0}\n">>, act(0, 0, "inc")], Reset, Step)).

invalid_action_and_version_test() ->
    {Reset, Step} = counter(),
    ?assertMatch([#{<<"ok">> := false}, #{<<"ok">> := false}, #{<<"ok">> := false},
                  #{<<"ok">> := false}, #{<<"ok">> := false}],
                 script([<<"{\"op\":\"step\",\"case\":0,\"index\":0,\"action\":{\"type\":\"int\",\"value\":\"01\"}}\n">>,
                         <<"{\"op\":\"hello\",\"protocol\":\"idealis.stdio-driver\",\"version\":2}\n">>,
                         <<"{\"op\":\"hello\"}\n">>,
                         <<"{\"op\":\"hello\",\"protocol\":\"idealis.stdio-driver\"}\n">>,
                         <<"[1]\n">>], Reset, Step)).

arity_and_end_hook_test() ->
    Self = self(),
    Reset = fun(Case) -> Self ! {reset, Case}, idealis_value:null() end,
    Step = fun(Action, Ctx) -> Self ! {step, Ctx}, Action end,
    End = fun(Case) -> Self ! {'end', Case} end,
    [_, #{<<"observation">> := Obs}, _] =
        script([<<"{\"op\":\"reset\",\"case\":3}\n">>, act(3, 0, "x"),
                <<"{\"op\":\"end\",\"case\":3}\n">>], Reset, Step, #{'end' => End}),
    ?assertEqual(#{<<"type">> => <<"string">>, <<"value">> => <<"x">>}, Obs),
    ?assertEqual({reset, 3}, receive {reset, _} = M1 -> M1 after 0 -> none end),
    ?assertEqual({step, #{'case' => 3, index => 0}}, receive {step, _} = M2 -> M2 after 0 -> none end),
    ?assertEqual({'end', 3}, receive {'end', _} = M3 -> M3 after 0 -> none end).

blank_lines_get_no_response_test() ->
    {Reset, Step} = counter(),
    Responses = script([<<"\n">>, <<"  \r\n">>, <<"{\"op\":\"reset\",\"case\":0}\r\n">>], Reset, Step),
    ?assertEqual([#{<<"ok">> => true, <<"observation">> => int(0)}], Responses).

run_line(Processes) ->
    iolist_to_binary(["{\"op\":\"run\",\"case\":0,\"processes\":",
                      json:encode(Processes), "}\n"]).

str(S) -> #{<<"type">> => <<"string">>, <<"value">> => S}.

run_without_option_test() ->
    {Reset, Step} = counter(),
    [R] = script([run_line([[]])], Reset, Step),
    ?assertMatch(#{<<"ok">> := false}, R).

run_op_test() ->
    {Reset, Step} = counter(),
    Self = self(),
    Run = fun(Ps, Case) ->
        Self ! {seen, Ps, Case},
        [#{process => 0, index => 0, kind => invoke, at => -5},
         #{process => 0, index => 0, kind => return, at => 7, observation => idealis_value:int(1)}]
    end,
    [R] = script([run_line([[str(<<"a">>)], []])], Reset, Step, #{run => Run}),
    ?assertEqual(#{<<"ok">> => true,
                   <<"events">> => [#{<<"process">> => 0, <<"index">> => 0,
                                      <<"kind">> => <<"invoke">>, <<"at">> => <<"-5">>},
                                    #{<<"process">> => 0, <<"index">> => 0,
                                      <<"kind">> => <<"return">>, <<"at">> => <<"7">>,
                                      <<"observation">> => int(1)}]}, R),
    receive {seen, Ps, Case} ->
        ?assertEqual(0, Case),
        ?assertEqual([[idealis_value:string(<<"a">>)], []], Ps)
    after 0 -> error(not_called)
    end,
    Bad = fun(_, _) -> [#{process => 0, index => 0, kind => start, at => 1}] end,
    [B] = script([run_line([[]])], Reset, Step, #{run => Bad}),
    ?assertMatch(#{<<"ok">> := false}, B),
    [C] = script([<<"{\"op\":\"run\",\"case\":0,\"processes\":3}\n">>], Reset, Step, #{run => Run}),
    ?assertMatch(#{<<"ok">> := false}, C).

run_processes_test() ->
    Call = fun(Action, #{process := P, index := I}) ->
        idealis_value:string(iolist_to_binary(
            [idealis_value:to_native(Action), $@, integer_to_list(P), $., integer_to_list(I)]))
    end,
    Events = idealis_driver:run_processes(
               [[idealis_value:string(<<"a">>), idealis_value:string(<<"b">>)],
                [idealis_value:string(<<"c">>)]], Call),
    ?assertEqual(6, length(Events)),
    At = fun(P, I, K) ->
        [#{at := T}] = [E || #{process := P0, index := I0, kind := K0} = E <- Events,
                             P0 =:= P, I0 =:= I, K0 =:= K],
        T
    end,
    [?assert(At(P, I, return) >= At(P, I, invoke)) || {P, I} <- [{0, 0}, {0, 1}, {1, 0}]],
    ?assert(At(0, 1, invoke) >= At(0, 0, return)),
    [Obs] = [O || #{process := 0, index := 1, kind := return, observation := O} <- Events],
    ?assertEqual(idealis_value:string(<<"b@0.1">>), Obs).

run_processes_failure_test() ->
    Call = fun(Action) ->
        case idealis_value:to_native(Action) of
            <<"boom">> -> error(boom);
            _ -> Action
        end
    end,
    ?assertError({run_processes_failed, [{process, 1, {error, boom}}]},
                 idealis_driver:run_processes([[idealis_value:string(<<"a">>)],
                                               [idealis_value:string(<<"boom">>)]], Call)).
