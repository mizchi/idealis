set -eu
output=$1
binary=$(find crates/rtla-compiler/target/release/build -path '*/out/quint_generated-*' -type f -perm -u+x ! -name '*.d' | head -n 2)
test -n "$binary"
test "$(printf '%s\n' "$binary" | wc -l)" -eq 1
mkdir "$output"
cp "$binary" "$output/quint-bench"
binary_sha=$(shasum -a 256 "$output/quint-bench" | cut -d ' ' -f 1)
bench_sha=$(shasum -a 256 crates/rtla-compiler/benches/quint_generated.rs | cut -d ' ' -f 1)
input_sha=$(shasum -a 256 crates/rtla-compiler/tests/quint-generated.json | cut -d ' ' -f 1)
printf '{"binarySha256":"%s","benchSha256":"%s","inputSha256":"%s"}\n' "$binary_sha" "$bench_sha" "$input_sha" > "$output/criterion.json"
git rev-parse HEAD > "$output/revision.txt"
