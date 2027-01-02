/* C interface of mojifolia. Link with mojifolia_c. */
#ifndef MOJIFOLIA_H
#define MOJIFOLIA_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Status codes, grouped like the exit codes of the command line tool. */
#define MOJIFOLIA_OK 0
#define MOJIFOLIA_USAGE 2    /* null argument, bad string or options */
#define MOJIFOLIA_INPUT 3    /* input cannot be read or is over a limit */
#define MOJIFOLIA_MODEL 4    /* manifest, model, dictionary or language */
#define MOJIFOLIA_INTERNAL 5 /* inference failed or an internal error */

typedef struct mojifolia_engine mojifolia_engine;

/* Every `char **error` may be NULL. On failure it receives a message, on
 * success NULL. Free messages and results with mojifolia_string_free. */

/* Load the models of a manifest once and reuse the engine. One engine may be
 * used from several threads at a time. */
int mojifolia_engine_new(const char *manifest_path, mojifolia_engine **engine,
                         char **error);
void mojifolia_engine_free(mojifolia_engine *engine);

/* Read a PNG, JPEG, WebP or PDF document of `len` bytes into `*json`, see
 * docs/bindings.md. `engine` may be NULL to read only text stored in a PDF.
 * `options_json` may be NULL, or an object such as
 * {"language":"ja","orient":false,"deskew":false,"tables":false,"review":false} */
int mojifolia_read(const mojifolia_engine *engine, const uint8_t *data,
                   size_t len, const char *options_json, char **json,
                   char **error);

/* Like mojifolia_read, but `*json` holds safety data sheet sections. */
int mojifolia_read_sds(const mojifolia_engine *engine, const uint8_t *data,
                       size_t len, const char *options_json, char **json,
                       char **error);

/* Find where the text lines of a PNG, JPEG or WebP are, without reading them,
 * see docs/json.md. Of the options, "orient", "detection_max_side" and "region"
 * ([left, top, width, height] in pixels) apply. */
int mojifolia_detect(const mojifolia_engine *engine, const uint8_t *data,
                     size_t len, const char *options_json, char **json,
                     char **error);

/* Like mojifolia_detect for 8-bit RGB pixels, row major without padding, such
 * as a screen capture. `len` is width * height * 3. */
int mojifolia_detect_rgb(const mojifolia_engine *engine, uint32_t width,
                         uint32_t height, const uint8_t *rgb, size_t len,
                         const char *options_json, char **json, char **error);

void mojifolia_string_free(char *string);

#ifdef __cplusplus
}
#endif
#endif
