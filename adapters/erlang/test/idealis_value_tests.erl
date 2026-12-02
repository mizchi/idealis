-module(idealis_value_tests).
-include_lib("eunit/include/eunit.hrl").

-define(V, idealis_value).

int_canonical_test() ->
    ?assertEqual(<<"{\"type\":\"int\",\"value\":\"42\"}">>, ?V:encode(?V:int(42))),
    ?assertEqual(<<"{\"type\":\"int\",\"value\":\"-7\"}">>, ?V:encode(?V:int(-7))),
    ?assertEqual(<<"{\"type\":\"int\",\"value\":\"0\"}">>, ?V:encode(?V:int(0))),
    Big = 9007199254740993123456789,
    ?assertEqual(#{<<"type">> => <<"int">>, <<"value">> => <<"9007199254740993123456789">>},
                 ?V:int(Big)),
    ?assertEqual(Big, ?V:to_native(?V:int(Big))).

int_rejects_float_test() ->
    ?assertError({invalid_value, _}, ?V:int(1.0)),
    ?assertError({invalid_value, _}, ?V:from_native(1.5)).

int_rejects_non_canonical_test_() ->
    [?_assertError({invalid_value, _},
                   ?V:normalize(#{<<"type">> => <<"int">>, <<"value">> => S}))
     || S <- [<<"01">>, <<"-0">>, <<"+1">>, <<"1\n">>, <<"1.0">>, <<"">>, <<"-">>]].

scalars_test() ->
    ?assertEqual(<<"{\"type\":\"null\"}">>, ?V:encode(?V:null())),
    ?assertEqual(<<"{\"type\":\"bool\",\"value\":true}">>, ?V:encode(?V:bool(true))),
    ?assertEqual(<<"{\"type\":\"string\",\"value\":\"h\\\"é\"}"/utf8>>,
                 ?V:encode(?V:string(<<"h\"é"/utf8>>))),
    ?assertEqual(<<"{\"type\":\"bytes\",\"value\":\"00ff\"}">>, ?V:encode(?V:bytes(<<0, 255>>))),
    ?assertError({invalid_value, _},
                 ?V:normalize(#{<<"type">> => <<"bytes">>, <<"value">> => <<"00FF">>})),
    ?assertError({invalid_value, _},
                 ?V:normalize(#{<<"type">> => <<"null">>, <<"value">> => null})).

record_ordering_test() ->
    R = ?V:record(#{<<"😀"/utf8>> => ?V:bool(false), <<"">> => ?V:bytes(<<0, 255>>),
                    <<"b">> => ?V:int(1)}),
    ?assertEqual(<<"{\"type\":\"record\",\"value\":[[\"\",{\"type\":\"bytes\",\"value\":\"00ff\"}],"
                   "[\"b\",{\"type\":\"int\",\"value\":\"1\"}],"
                   "[\"😀\",{\"type\":\"bool\",\"value\":false}]]}"/utf8>>,
                 ?V:encode(R)),
    ?assertError({invalid_value, _}, ?V:record([{<<"a">>, ?V:null()}, {<<"a">>, ?V:null()}])).

set_and_map_ordering_test() ->
    S = ?V:set([?V:int(2), ?V:int(1), ?V:int(2)]),
    ?assertEqual(<<"{\"type\":\"set\",\"value\":[{\"type\":\"int\",\"value\":\"1\"},"
                   "{\"type\":\"int\",\"value\":\"2\"}]}">>, ?V:encode(S)),
    M = ?V:map([{?V:string(<<"x">>), ?V:null()}, {?V:int(-2), ?V:list([])}]),
    ?assertEqual(<<"{\"type\":\"map\",\"value\":[[{\"type\":\"int\",\"value\":\"-2\"},"
                   "{\"type\":\"list\",\"value\":[]}],[{\"type\":\"string\",\"value\":\"x\"},"
                   "{\"type\":\"null\"}]]}">>, ?V:encode(M)),
    ?assertError({invalid_value, _}, ?V:map([{?V:int(1), ?V:null()}, {?V:int(1), ?V:int(2)}])).

native_roundtrip_test() ->
    Native = #{<<"n">> => null, <<"xs">> => [1, true, <<"s">>],
               <<"b">> => {bytes, <<1, 2>>}, <<"s">> => {set, [1, 2]},
               <<"m">> => {map, [{1, <<"one">>}]}, <<"mv">> => {model_value, <<"p_1">>}},
    ?assertEqual(Native, ?V:to_native(?V:from_native(Native))).

shared_fixture_test() ->
    Path = filename:join([filename:dirname(?FILE), "..", "..", "..",
                          "fixtures", "portable-values.json"]),
    ?assertMatch({ok, _}, file:read_file(Path)),
    {ok, Bin} = file:read_file(Path),
    #{<<"valid">> := Valid, <<"invalid">> := Invalid} = json:decode(Bin),
    [?assertEqual({Name, Canonical}, {Name, ?V:encode(Input)})
     || #{<<"name">> := Name, <<"input">> := Input, <<"canonical">> := Canonical} <- Valid],
    [?assertEqual({Name, false}, {Name, ?V:is_value(Input)})
     || #{<<"name">> := Name, <<"input">> := Input} <- Invalid],
    %% Entries given as raw JSON must be rejected at decode or validation.
    [?assertEqual({Name, false},
                  {Name, try ?V:is_value(json:decode(Json)) catch _:_ -> false end})
     || #{<<"name">> := Name, <<"json">> := Json} <- Invalid],
    ok.

record_field_name_must_be_string_test_() ->
    Bad = [#{<<"type">> => <<"record">>, <<"value">> => [[1, #{<<"type">> => <<"null">>}]]},
           #{<<"type">> => <<"record">>, <<"value">> => [[[<<"a">>], #{<<"type">> => <<"null">>}]]},
           #{<<"type">> => <<"record">>, <<"value">> => [[<<"a">>]]}],
    [[?_assertError({invalid_value, _}, ?V:normalize(R)), ?_assertEqual(false, ?V:is_value(R))]
     || R <- Bad].

scalar_payload_must_be_string_test_() ->
    [?_assertEqual(false, ?V:is_value(#{<<"type">> => T, <<"value">> => 1}))
     || T <- [<<"int">>, <<"string">>, <<"bytes">>, <<"model-value">>]].

non_pair_entries_rejected_test_() ->
    [?_assertError({invalid_value, _}, ?V:from_native({map, [{1, 2}, 1.5]})),
     ?_assertError({invalid_value, _}, ?V:record([{<<"a">>, ?V:null()}, x])),
     ?_assertError({invalid_value, _}, ?V:map([{?V:int(1), ?V:null()}, x])),
     ?_assertError({invalid_value, _}, ?V:record([{1, ?V:null()}]))].
