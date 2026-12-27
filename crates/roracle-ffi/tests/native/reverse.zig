// The same function as reverse.c, with the declarations of roracle_ffi.h written in Zig.
const Output = extern struct { data: [*]u8, capacity: usize, len: usize };
const Timing = extern struct { elapsed_ns: u64, iterations: u64, checked: u32 };

const ok: u32 = 0;
const buffer_too_small: u32 = 4;
const unsupported_version: u32 = 5;
const checked_last: u32 = 2;

export fn reverse(
    version: u32,
    input: [*]const u8,
    len: usize,
    iterations: u32,
    output: *Output,
    timing: ?*Timing,
) callconv(.c) u32 {
    if (version != 1) return unsupported_version;
    output.len = len;
    if (len > output.capacity) return buffer_too_small;
    for (0..iterations) |_| {
        for (0..len) |i| output.data[i] = input[len - 1 - i];
    }
    if (timing) |t| {
        // This example has no clock. The caller can still time the whole call.
        t.iterations = iterations;
        t.checked = checked_last;
    }
    return ok;
}
