%% Portable values (docs/portable-core.md "値とトレース").
%%
%% A portable value is represented as the decoded tagged JSON:
%% a map with binary keys, e.g. #{<<"type">> => <<"int">>, <<"value">> => <<"42">>}.
%% Constructors return values in canonical form (sorted record fields,
%% sorted and deduplicated set elements, sorted map entries).
-module(idealis_value).

-export([null/0, bool/1, int/1, string/1, bytes/1, list/1, record/1, set/1,
         map/1, model_value/1]).
-export([type/1, normalize/1, is_value/1, to_native/1, from_native/1,
         encode/1, encode_json/1]).

-type value() :: #{binary() => term()}.
-export_type([value/0]).

-define(T(Type), #{<<"type">> => Type}).
-define(TV(Type, V), #{<<"type">> => Type, <<"value">> => V}).
%% Pattern forms.
-define(PT(Type), #{<<"type">> := Type}).
-define(PTV(Type, V), #{<<"type">> := Type, <<"value">> := V}).

%%% Constructors

-spec null() -> value().
null() -> ?T(<<"null">>).

-spec bool(boolean()) -> value().
bool(B) when is_boolean(B) -> ?TV(<<"bool">>, B);
bool(B) -> erlang:error({invalid_value, {bool, B}}).

%% Any Erlang integer, including bignums. Floats are rejected.
-spec int(integer()) -> value().
int(I) when is_integer(I) -> ?TV(<<"int">>, integer_to_binary(I));
int(I) -> erlang:error({invalid_value, {int, I}}).

%% UTF-8 binary (or unicode chardata).
-spec string(unicode:chardata()) -> value().
string(S) -> ?TV(<<"string">>, utf8(S)).

%% Raw bytes, encoded as lower-case hex.
-spec bytes(binary()) -> value().
bytes(B) when is_binary(B) -> ?TV(<<"bytes">>, binary:encode_hex(B, lowercase));
bytes(B) -> erlang:error({invalid_value, {bytes, B}}).

-spec list([value()]) -> value().
list(L) when is_list(L) -> ?TV(<<"list">>, [normalize(V) || V <- L]);
list(L) -> erlang:error({invalid_value, {list, L}}).

%% Fields as a map with binary keys or a list of {Field, Value}.
-spec record(#{unicode:chardata() => value()} | [{unicode:chardata(), value()}]) -> value().
record(M) when is_map(M) -> record(maps:to_list(M));
record(L) when is_list(L) ->
    Fields = lists:sort([{utf8(K), normalize(V)} || {K, V} <- pairs(record, L)]),
    no_duplicates(record, [K || {K, _} <- Fields]),
    ?TV(<<"record">>, [[K, V] || {K, V} <- Fields]);
record(X) -> erlang:error({invalid_value, {record, X}}).

-spec set([value()]) -> value().
set(L) when is_list(L) ->
    Keyed = lists:ukeysort(1, [{encode_canonical(N), N} || N <- [normalize(V) || V <- L]]),
    ?TV(<<"set">>, [N || {_, N} <- Keyed]);
set(X) -> erlang:error({invalid_value, {set, X}}).

%% Entries as an Erlang map (value() keys) or a list of {Key, Value}.
-spec map(#{value() => value()} | [{value(), value()}]) -> value().
map(M) when is_map(M) -> map(maps:to_list(M));
map(L) when is_list(L) ->
    Entries = lists:sort([{encode_canonical(NK), NK, normalize(V)}
                          || {K, V} <- pairs(map, L), NK <- [normalize(K)]]),
    no_duplicates(map, [E || {E, _, _} <- Entries]),
    ?TV(<<"map">>, [[K, V] || {_, K, V} <- Entries]);
map(X) -> erlang:error({invalid_value, {map, X}}).

-spec model_value(unicode:chardata()) -> value().
model_value(S) -> normalize(?TV(<<"model-value">>, utf8(S))).

%%% Inspectors

-spec type(value()) -> binary().
type(#{<<"type">> := T}) when is_binary(T) -> T;
type(X) -> erlang:error({invalid_value, X}).

-spec is_value(term()) -> boolean().
is_value(X) ->
    try normalize(X) of _ -> true catch error:{invalid_value, _} -> false end.

%% Validate a decoded value and return it in canonical form.
%% Raises error({invalid_value, _}).
-spec normalize(term()) -> value().
normalize(V) when is_map(V), map_size(V) > 2 -> erlang:error({invalid_value, V});
normalize(#{<<"type">> := <<"null">>} = V) when map_size(V) =:= 1 -> V;
normalize(?PTV(<<"bool">>, B)) -> bool(B);
normalize(?PTV(<<"int">>, S) = V) when is_binary(S) ->
    case canonical_int(S) of true -> V; false -> erlang:error({invalid_value, V}) end;
normalize(?PTV(<<"string">>, S) = V) when is_binary(S) -> _ = utf8(S), V;
normalize(?PTV(<<"model-value">>, S) = V) when is_binary(S) ->
    case identifier(S) of true -> V; false -> erlang:error({invalid_value, V}) end;
normalize(?PTV(<<"bytes">>, S) = V) when is_binary(S) ->
    case canonical_hex(S) of true -> V; false -> erlang:error({invalid_value, V}) end;
normalize(?PTV(<<"list">>, L)) when is_list(L) -> list(L);
normalize(?PTV(<<"set">>, L)) when is_list(L) -> set(L);
normalize(?PTV(<<"record">>, L) = V) when is_list(L) ->
    record([record_pair(V, P) || P <- L]);
normalize(?PTV(<<"map">>, L) = V) when is_list(L) ->
    map([pair(V, P) || P <- L]);
normalize(X) -> erlang:error({invalid_value, X}).

pair(_, [K, V]) -> {K, V};
pair(Whole, _) -> erlang:error({invalid_value, Whole}).

%% Decoded record fields: the name must already be a (UTF-8) string.
record_pair(_, [K, V]) when is_binary(K) -> {K, V};
record_pair(Whole, _) -> erlang:error({invalid_value, Whole}).

%% Native Erlang terms:
%%   null -> null, bool -> true | false, int -> integer(), string -> binary(),
%%   bytes -> {bytes, binary()}, list -> list(), record -> #{binary() => _},
%%   set -> {set, [_]}, map -> {map, [{K, V}]}, model-value -> {model_value, binary()}
-spec to_native(value()) -> term().
to_native(V0) ->
    case normalize(V0) of
        ?PT(<<"null">>) -> null;
        ?PTV(<<"bool">>, B) -> B;
        ?PTV(<<"int">>, S) -> binary_to_integer(S);
        ?PTV(<<"string">>, S) -> S;
        ?PTV(<<"model-value">>, S) -> {model_value, S};
        ?PTV(<<"bytes">>, S) -> {bytes, binary:decode_hex(S)};
        ?PTV(<<"list">>, L) -> [to_native(X) || X <- L];
        ?PTV(<<"record">>, L) -> maps:from_list([{K, to_native(X)} || [K, X] <- L]);
        ?PTV(<<"set">>, L) -> {set, [to_native(X) || X <- L]};
        ?PTV(<<"map">>, L) -> {map, [{to_native(K), to_native(X)} || [K, X] <- L]}
    end.

%% Inverse of to_native/1. Floats and other terms are rejected.
-spec from_native(term()) -> value().
from_native(null) -> null();
from_native(B) when is_boolean(B) -> bool(B);
from_native(I) when is_integer(I) -> int(I);
from_native(S) when is_binary(S) -> string(S);
from_native({bytes, B}) -> bytes(B);
from_native({model_value, S}) -> model_value(S);
from_native({set, L}) when is_list(L) -> set([from_native(X) || X <- L]);
from_native({map, L}) when is_list(L) ->
    map([{from_native(K), from_native(X)} || {K, X} <- pairs(map, L)]);
from_native(L) when is_list(L) -> list([from_native(X) || X <- L]);
from_native(M) when is_map(M) -> record([{K, from_native(X)} || {K, X} <- maps:to_list(M)]);
from_native(X) -> erlang:error({invalid_value, X}).

%% Canonical JSON (binary) of a portable value.
-spec encode(value()) -> binary().
encode(V) -> encode_canonical(normalize(V)).

%% encode/1 for a value that is already normalized.
encode_canonical(N) -> iolist_to_binary(encode_json(N)).

%% JSON encoder with sorted object keys. Accepts maps with binary keys,
%% lists, binaries (strings), integers, true/false/null.
-spec encode_json(term()) -> iodata().
encode_json(M) when is_map(M) ->
    Pairs = lists:sort(maps:to_list(M)),
    [${, join([[json:encode(K), $:, encode_json(V)] || {K, V} <- Pairs]), $}];
encode_json(L) when is_list(L) -> [$[, join([encode_json(V) || V <- L]), $]];
encode_json(B) when is_binary(B) -> json:encode(B);
encode_json(I) when is_integer(I) -> integer_to_binary(I);
encode_json(true) -> <<"true">>;
encode_json(false) -> <<"false">>;
encode_json(null) -> <<"null">>;
encode_json(X) -> erlang:error({unencodable, X}).

%%% Internal

join([]) -> [];
join([H | T]) -> [H | [[$,, X] || X <- T]].

utf8(S) ->
    try unicode:characters_to_binary(S) of
        B when is_binary(B) -> B;
        _ -> erlang:error({invalid_value, {string, S}})
    catch error:badarg -> erlang:error({invalid_value, {string, S}})
    end.

%% [{K, V}] entries; anything else is rejected rather than skipped.
pairs(Kind, L) ->
    [case E of
         {_, _} -> E;
         _ -> erlang:error({invalid_value, {Kind, E}})
     end || E <- L].

no_duplicates(Kind, Keys) ->
    case length(Keys) =:= length(lists:usort(Keys)) of
        true -> ok;
        false -> erlang:error({invalid_value, {duplicate_key, Kind}})
    end.

canonical_int(<<"0">>) -> true;
canonical_int(<<"-", Rest/binary>>) -> positive(Rest);
canonical_int(S) -> positive(S).

positive(<<D, Rest/binary>>) when D >= $1, D =< $9 -> digits(Rest);
positive(_) -> false.

digits(<<>>) -> true;
digits(<<D, Rest/binary>>) when D >= $0, D =< $9 -> digits(Rest);
digits(_) -> false.

%% [A-Za-z_][A-Za-z0-9_]*
identifier(<<C, Rest/binary>>) when (C >= $A andalso C =< $Z) orelse (C >= $a andalso C =< $z)
                                   orelse C =:= $_ ->
    identifier_rest(Rest);
identifier(_) -> false.

identifier_rest(<<>>) -> true;
identifier_rest(<<C, Rest/binary>>) when (C >= $A andalso C =< $Z) orelse (C >= $a andalso C =< $z)
                                        orelse (C >= $0 andalso C =< $9) orelse C =:= $_ ->
    identifier_rest(Rest);
identifier_rest(_) -> false.

canonical_hex(S) when byte_size(S) rem 2 =:= 0 -> hex(S);
canonical_hex(_) -> false.

hex(<<>>) -> true;
hex(<<C, Rest/binary>>) when (C >= $0 andalso C =< $9) orelse (C >= $a andalso C =< $f) -> hex(Rest);
hex(_) -> false.
