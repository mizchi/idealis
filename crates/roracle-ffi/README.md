# roracle-ffi

C・Zig・Bloodなどの実装を、C ABIの関数1つで[`roracle`](../roracle)から照合・計測するcrate。crates.ioには公開していない。

ABIの定義は[roracle_ffi.h](include/roracle_ffi.h)にある。実装側は`roracle_run`型の関数をexportする。

```c
uint32_t reverse(uint32_t version, const uint8_t *input, size_t input_len,
                 uint32_t iterations, roracle_output *output, roracle_timing *timing);
```

Rust側は関数ポインタを`Native`に渡す。

```rust,ignore
use roracle_ffi::Native;

// SAFETY: reverseはヘッダーの規約に従う。
let mut native = unsafe { Native::new(reverse, 4096, 1 << 24) };
group.measured_function("native", move |input: &Vec<u8>, iterations| native.measure(input, iterations));
```

| 項目     | 規約                                                                                               |
| -------- | -------------------------------------------------------------------------------------------------- |
| 版       | 第1引数で渡す。実装は対応しない版なら`RORACLE_UNSUPPORTED_VERSION`を返す                           |
| 入力     | 長さ付きのバイト列。NULや不正なUTF-8を含んでよい。空でもポインタはNULLにならない                   |
| 出力     | 領域は呼び出し側が所有し、呼び出しの間だけ有効。実装は`len`に書いた長さを入れる                    |
| 容量不足 | `len`に必要な容量を入れて`RORACLE_BUFFER_TOO_SMALL`を返す。上限以内なら領域を広げて1回だけ呼び直す |
| 失敗     | `ERROR`・`UNKNOWN`・`INVALID`を返す。出力には結果の代わりにUTF-8のメッセージを入れられる           |
| 計測     | `timing`がNULLなら結果だけを返す。NULLでなければ、総経過ns・実行した周回数・どの周の出力かを入れる |

引数の構造化はABIでは決めない。複数の値を渡すときは、両側で同じバイト列の形式を決める。

`observe`は観測だけ、`measure`は観測と内部の計測値を返す。`measured_function`に登録すれば、`TimingBasis::Kernel`は内部の時間を、`TimingBasis::Call`は領域の準備とコピーを含む呼び出し全体を比べる。

規約に反する長さや未知の値は`Error`の観測にし、次の呼び出しはそのまま続けられる。前の結果は次の呼び出しの前に消す。領域外への書き込みやunwindは検出できない。

Cの例は[reverse.c](tests/native/reverse.c)、Zigの例は[reverse.zig](tests/native/reverse.zig)。どちらも同じ入力でRustの基準実装と照合する。Zigのテストは`just roracle-ffi-zig-test`で実行する。

[対応チェックリスト](SUPPORT.md)
