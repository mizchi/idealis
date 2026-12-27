/* Reverses the input bytes. An input that starts with '!' selects a failure. */
#include "roracle_ffi.h"
#include <string.h>
#include <time.h>

static uint64_t now_ns(void) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  return (uint64_t)now.tv_sec * 1000000000u + (uint64_t)now.tv_nsec;
}

static uint32_t message(roracle_output *output, const char *text, uint32_t status) {
  size_t len = strlen(text);
  if (len > output->capacity) len = output->capacity;
  memcpy(output->data, text, len);
  output->len = len;
  return status;
}

uint32_t reverse(uint32_t version, const uint8_t *input, size_t len, uint32_t iterations,
                 roracle_output *output, roracle_timing *timing) {
  if (version != RORACLE_FFI_VERSION) return RORACLE_UNSUPPORTED_VERSION;
  if (len > 1 && input[0] == '!') {
    switch (input[1]) {
    case 'e': return message(output, "native failure", RORACLE_ERROR);
    case 'u': return RORACLE_UNKNOWN;
    case 'i': return message(output, "bad input", RORACLE_INVALID);
    case 'o': output->len = output->capacity + 1; return RORACLE_OK;
    case 's': output->len = output->capacity; return RORACLE_BUFFER_TOO_SMALL;
    case 'n': output->len = 4; return RORACLE_OK; /* claims a length without writing */
    case '?': return 99;
    }
  }
  if (len > output->capacity) {
    output->len = len;
    return RORACLE_BUFFER_TOO_SMALL;
  }
  uint64_t start = now_ns();
  for (uint32_t pass = 0; pass < iterations; pass++)
    for (size_t i = 0; i < len; i++)
      ((volatile uint8_t *)output->data)[i] = input[len - 1 - i];
  if (timing) {
    timing->elapsed_ns = now_ns() - start;
    timing->iterations = iterations;
    timing->checked = RORACLE_CHECKED_LAST;
  }
  output->len = len;
  return RORACLE_OK;
}

uint32_t other_version(uint32_t version, const uint8_t *input, size_t len, uint32_t iterations,
                       roracle_output *output, roracle_timing *timing) {
  (void)input, (void)len, (void)iterations, (void)output, (void)timing;
  return version == 2 ? RORACLE_OK : RORACLE_UNSUPPORTED_VERSION;
}
