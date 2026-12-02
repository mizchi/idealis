%% Driver side of the idealis stdio driver protocol (docs/stdio-driver.md).
%%
%% The host (`idealis drive`) sends one JSON request per line on stdin; the
%% driver answers each with exactly one JSON line on stdout. The driver only
%% runs reset / step against the SUT and returns observations; it never
%% computes expected values.
%%
%% ResetFun: fun() -> Observation | fun(Case) -> Observation
%% StepFun:  fun(Action) -> Observation | fun(Action, #{case, index}) -> Observation
%% Action and Observation are portable values (see idealis_value).
%%
%% Concurrent runs (op `run`): pass `run => fun(Processes, Case) -> Events` in
%% Opts, usually `fun(Ps, _) -> idealis_driver:run_processes(Ps, Call) end`.
-module(idealis_driver).

-export([run/2, run/3, handle_line/2, run_processes/2]).

-define(PROTOCOL, <<"idealis.stdio-driver">>).
-define(VERSION, 1).

-type opts() :: #{read => fun(() -> {ok, binary()} | eof),
                  write => fun((iodata()) -> any()),
                  'end' => fun((integer() | undefined) -> any()),
                  run => fun(([[term()]], integer()) -> [event()]),
                  log => boolean()}.
%% One event of a concurrent run. `at` is a monotonic time shared by all
%% processes of the run (erlang:monotonic_time/0 is).
-type event() :: #{process := non_neg_integer(), index := non_neg_integer(),
                   kind := invoke | return, at := integer(),
                   observation => term()}.
-export_type([opts/0, event/0]).

-spec run(function(), function()) -> ok.
run(ResetFun, StepFun) -> run(ResetFun, StepFun, #{}).

%% Runs until the reader reports eof, then returns ok. A caller started with
%% `erl -noshell -s Mod main` should call erlang:halt(0) afterwards.
%%
%% Without a `write` option the protocol goes to the `user` io server
%% (stdout). So that nothing else lands there, the calling process's group
%% leader is switched to standard_error for the duration of the loop (callbacks
%% and processes they spawn inherit it), and logger's default handler is moved
%% to standard_error. Processes started before run/3 keep their group leader.
-spec run(function(), function(), opts()) -> ok.
run(ResetFun, StepFun, Opts) ->
    Read = maps:get(read, Opts, fun read_stdin/0),
    Write = maps:get(write, Opts, fun write_stdout/1),
    case {maps:is_key(read, Opts), maps:is_key(write, Opts)} of
        {true, true} -> ok;
        _ -> ok = io:setopts(user, [binary, {encoding, unicode}])
    end,
    Handlers = #{reset => ResetFun, step => StepFun,
                 'end' => maps:get('end', Opts, fun(_) -> ok end),
                 run => maps:get(run, Opts, undefined)},
    put(idealis_driver_log, maps:get(log, Opts, true)),
    case maps:is_key(write, Opts) of
        true -> loop(Read, Write, Handlers);
        false ->
            ok = logger_to_stderr(),
            Leader = group_leader(),
            group_leader(whereis(standard_error), self()),
            try loop(Read, Write, Handlers)
            after group_leader(Leader, self())
            end
    end.

%% logger_std_h refuses to change `type` at runtime, so the default handler
%% is replaced with one of the same level, filters and formatter.
logger_to_stderr() ->
    case logger:get_handler_config(default) of
        {ok, #{module := logger_std_h, config := #{type := Type}} = Config}
          when Type =:= standard_io; Type =:= user ->
            Keep = maps:with([level, filter_default, filters, formatter], Config),
            ok = logger:remove_handler(default),
            ok = logger:add_handler(default, logger_std_h,
                                    Keep#{config => #{type => standard_error}});
        _ -> ok
    end.

loop(Read, Write, Handlers) ->
    case Read() of
        eof -> ok;
        {ok, Line} ->
            case string:trim(Line, both, [$\s, $\t, $\r, $\n, "\r\n"]) of
                <<>> -> ok; % blank lines get no response (docs/stdio-driver.md)
                _ -> Write([handle_line(Line, Handlers), $\n])
            end,
            loop(Read, Write, Handlers)
    end.

%% One request line -> one response line (without the newline).
-spec handle_line(binary(), map()) -> binary().
handle_line(Line, Handlers) ->
    Response =
        try json:decode(string:trim(Line, trailing, "\r\n")) of
            Request when is_map(Request) -> dispatch(Request, Handlers);
            _ -> failure(<<"request is not a JSON object">>)
        catch
            Class:Reason -> failure(fmt("invalid JSON request: ~p:~p", [Class, Reason]))
        end,
    iolist_to_binary(idealis_value:encode_json(Response)).

dispatch(#{<<"op">> := <<"hello">>} = R, _) ->
    case {maps:get(<<"protocol">>, R, undefined), maps:get(<<"version">>, R, undefined)} of
        {?PROTOCOL, ?VERSION} -> #{<<"ok">> => true, <<"version">> => ?VERSION};
        {P, V} -> failure(fmt("unsupported protocol ~ts version ~p", [show(P), V]))
    end;
dispatch(#{<<"op">> := <<"reset">>} = R, #{reset := Reset}) ->
    Case = maps:get(<<"case">>, R, undefined),
    observe(fun() -> apply_arity(Reset, [], [Case]) end);
dispatch(#{<<"op">> := <<"step">>} = R, #{step := Step}) ->
    case maps:find(<<"action">>, R) of
        error -> failure(<<"step without action">>);
        {ok, Action0} ->
            Ctx = #{'case' => maps:get(<<"case">>, R, undefined),
                    index => maps:get(<<"index">>, R, undefined)},
            observe(fun() ->
                Action = idealis_value:normalize(Action0),
                apply_arity(Step, [Action], [Action, Ctx])
            end)
    end;
dispatch(#{<<"op">> := <<"run">>}, #{run := undefined}) ->
    failure(<<"this driver does not support run (no run option)">>);
dispatch(#{<<"op">> := <<"run">>} = R, #{run := Run}) ->
    guarded(fun() ->
        Case = maps:get(<<"case">>, R, undefined),
        Processes = case maps:get(<<"processes">>, R, undefined) of
                        Ps when is_list(Ps) ->
                            [case P of
                                 L when is_list(L) -> [idealis_value:normalize(A) || A <- L];
                                 _ -> error(invalid_processes)
                             end || P <- Ps];
                        _ -> error(invalid_processes)
                    end,
        Events = Run(Processes, Case),
        is_list(Events) orelse error({run_did_not_return_a_list, Events}),
        #{<<"ok">> => true, <<"events">> => [wire_event(E) || E <- Events]}
    end);
dispatch(#{<<"op">> := <<"end">>} = R, #{'end' := End}) ->
    guarded(fun() -> End(maps:get(<<"case">>, R, undefined)), #{<<"ok">> => true} end);
dispatch(#{<<"op">> := <<"bye">>}, _) ->
    #{<<"ok">> => true};
dispatch(#{<<"op">> := Op}, _) ->
    failure(fmt("unknown op: ~ts", [show(Op)]));
dispatch(_, _) ->
    failure(<<"request without op">>).

wire_event(#{process := P, index := I, kind := Kind, at := At} = E)
  when is_integer(P), P >= 0, is_integer(I), I >= 0, is_integer(At),
       (Kind =:= invoke orelse Kind =:= return) ->
    Base = #{<<"process">> => P, <<"index">> => I,
             <<"kind">> => atom_to_binary(Kind), <<"at">> => integer_to_binary(At)},
    case Kind of
        invoke -> Base;
        return -> Base#{<<"observation">> => idealis_value:normalize(maps:get(observation, E))}
    end;
wire_event(E) ->
    error({invalid_run_event, E}).

%% Runs each process's actions in its own Erlang process, all released at
%% once, and returns the events for the `run` op. Call is
%% fun(Action) -> Observation or fun(Action, #{process, index}) -> Observation;
%% it runs in the spawned process, so the SUT it calls must be shared (a
%% registered server, an ets table, a database). Raises if a call raises.
-spec run_processes([[term()]], function()) -> [event()].
run_processes(Processes, Call) ->
    Parent = self(),
    Ref = make_ref(),
    Workers = [spawn_monitor(fun() -> worker(Parent, Ref, P, Actions, Call) end)
               || {P, Actions} <- lists:enumerate(0, Processes)],
    [Pid ! {go, Ref} || {Pid, _} <- Workers],
    Results = [collect(Ref, P, W) || {P, W} <- lists:enumerate(0, Workers)],
    case [Reason || {error, Reason} <- Results] of
        [] -> lists:append([Events || {ok, Events} <- Results]);
        Errors -> error({run_processes_failed, Errors})
    end.

worker(Parent, Ref, P, Actions, Call) ->
    receive {go, Ref} -> ok end,
    Result = try {ok, worker_events(P, Actions, Call)}
             catch Class:Reason -> {error, {process, P, {Class, Reason}}}
             end,
    Parent ! {Ref, self(), Result}.

worker_events(P, Actions, Call) ->
    lists:append(
        [begin
             Invoke = erlang:monotonic_time(),
             Obs = idealis_value:normalize(
                     apply_arity(Call, [Action], [Action, #{process => P, index => I}])),
             Return = erlang:monotonic_time(),
             [#{process => P, index => I, kind => invoke, at => Invoke},
              #{process => P, index => I, kind => return, at => Return, observation => Obs}]
         end || {I, Action} <- lists:enumerate(0, Actions)]).

collect(Ref, P, {Pid, Mon}) ->
    receive
        {Ref, Pid, Result} ->
            erlang:demonitor(Mon, [flush]),
            Result;
        {'DOWN', Mon, process, Pid, Reason} ->
            {error, {process, P, Reason}}
    end.

observe(Fun) ->
    guarded(fun() ->
        #{<<"ok">> => true, <<"observation">> => idealis_value:normalize(Fun())}
    end).

guarded(Fun) ->
    try Fun()
    catch Class:Reason:Stack ->
        get(idealis_driver_log) =/= false andalso
            io:format(standard_error, "idealis_driver: ~p:~p~n~p~n", [Class, Reason, Stack]),
        failure(fmt("~p:~p", [Class, Reason]))
    end.

apply_arity(Fun, Short, Long) ->
    case erlang:fun_info(Fun, arity) of
        {arity, N} when N =:= length(Short) -> apply(Fun, Short);
        _ -> apply(Fun, Long)
    end.

failure(Message) -> #{<<"ok">> => false, <<"error">> => Message}.

fmt(Format, Args) ->
    unicode:characters_to_binary(io_lib:format(Format, Args, [{chars_limit, 500}])).

show(B) when is_binary(B) -> B;
show(X) -> io_lib:format("~p", [X]).

read_stdin() ->
    case io:get_line(user, "") of
        eof -> eof;
        {error, _} -> eof;
        Line when is_binary(Line) -> {ok, Line};
        Line when is_list(Line) -> {ok, unicode:characters_to_binary(Line)}
    end.

%% io:put_chars is synchronous with the io server, so each response is handed
%% to the port before the next request is read.
write_stdout(Data) -> ok = io:put_chars(user, Data).
