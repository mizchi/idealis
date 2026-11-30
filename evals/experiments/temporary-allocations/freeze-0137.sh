set -eu
output=$1
binary=$(find crates/rtlc/target/release/build -path '*/out/safety-*' -type f -perm -u+x ! -name '*.d' | head -n 2)
test -n "$binary"
test "$(printf '%s\n' "$binary" | wc -l)" -eq 1
mkdir "$output"
cp "$binary" "$output/safety-bench"
binary_sha=$(shasum -a 256 "$output/safety-bench" | cut -d ' ' -f 1)
bench_sha=$(shasum -a 256 crates/rtlc/src/benchmarks.rs | cut -d ' ' -f 1)
printf '{"binarySha256":"%s","benchSha256":"%s"}\n' "$binary_sha" "$bench_sha" > "$output/criterion.json"
git rev-parse HEAD > "$output/revision.txt"
