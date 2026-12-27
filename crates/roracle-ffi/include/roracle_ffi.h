/* The function that a native implementation exports to be checked by roracle-ffi. */
#ifndef RORACLE_FFI_H
#define RORACLE_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define RORACLE_FFI_VERSION 1u

/* Return values. For every value except OK and BUFFER_TOO_SMALL the output holds an
 * optional UTF-8 message instead of a result. */
#define RORACLE_OK 0u
#define RORACLE_ERROR 1u
#define RORACLE_UNKNOWN 2u
#define RORACLE_INVALID 3u
#define RORACLE_BUFFER_TOO_SMALL 4u
#define RORACLE_UNSUPPORTED_VERSION 5u

/* Values of roracle_timing.checked: which iteration produced the output. */
#define RORACLE_CHECKED_EVERY 0u
#define RORACLE_CHECKED_FIRST 1u
#define RORACLE_CHECKED_LAST 2u

/* Owned by the caller and valid only during the call.
 * Write at most `capacity` bytes to `data`, then set `len`. `len` is 0 on entry.
 * If the result does not fit, set `len` to the required capacity and return
 * RORACLE_BUFFER_TOO_SMALL. The caller may then call again with a larger buffer. */
typedef struct roracle_output {
  uint8_t *data;
  size_t capacity;
  size_t len;
} roracle_output;

/* Owned by the caller. All fields are 0 on entry.
 * `elapsed_ns` is the total time of `iterations` iterations, without copying the
 * input and the output. Leave `iterations` at 0 when nothing was measured. */
typedef struct roracle_timing {
  uint64_t elapsed_ns;
  uint64_t iterations;
  uint32_t checked;
} roracle_timing;

/* Run the implementation `iterations` times on `input` and write one result.
 *
 * `version` is RORACLE_FFI_VERSION of the caller. Return RORACLE_UNSUPPORTED_VERSION
 * for any other version, before reading the other arguments.
 * `input` is never NULL and may contain NUL bytes and invalid UTF-8. `input_len` may be 0.
 * `timing` is NULL when only the result is wanted; `iterations` is then 1.
 * The function must not keep any pointer after it returns, and must not unwind. */
typedef uint32_t (*roracle_run)(uint32_t version, const uint8_t *input,
                                size_t input_len, uint32_t iterations,
                                roracle_output *output, roracle_timing *timing);

#ifdef __cplusplus
}
#endif

#endif
