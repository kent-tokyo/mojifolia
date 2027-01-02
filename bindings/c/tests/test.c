/* usage: test <manifest.toml> <image> <pdf>   Prints the JSON of both. */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "mojifolia.h"

static uint8_t *load(const char *path, size_t *len) {
    FILE *f = fopen(path, "rb");
    assert(f);
    fseek(f, 0, SEEK_END);
    *len = (size_t)ftell(f);
    rewind(f);
    uint8_t *data = malloc(*len);
    assert(fread(data, 1, *len, f) == *len);
    fclose(f);
    return data;
}

int main(int argc, char **argv) {
    assert(argc == 4);
    mojifolia_engine *engine = NULL;
    char *json = NULL, *error = NULL;

    assert(mojifolia_engine_new("no-such.toml", &engine, &error) == MOJIFOLIA_MODEL);
    assert(engine == NULL && error != NULL);
    mojifolia_string_free(error);
    assert(mojifolia_read(NULL, NULL, 0, NULL, &json, NULL) == MOJIFOLIA_USAGE);

    size_t pdf_len, image_len;
    uint8_t *pdf = load(argv[3], &pdf_len), *image = load(argv[2], &image_len);
    /* Stored text needs no engine. */
    assert(mojifolia_read(NULL, pdf, pdf_len, NULL, &json, &error) == MOJIFOLIA_OK);
    puts(json);
    mojifolia_string_free(json);
    assert(mojifolia_read(NULL, pdf, pdf_len, "{\"x\":1}", &json, &error) == MOJIFOLIA_USAGE);
    assert(json == NULL);
    mojifolia_string_free(error);

    assert(mojifolia_engine_new(argv[1], &engine, &error) == MOJIFOLIA_OK);
    assert(mojifolia_read(engine, image, image_len, "{\"language\":\"ja\"}", &json, &error) == MOJIFOLIA_OK);
    puts(json);
    mojifolia_string_free(json);
    assert(mojifolia_read_sds(engine, image, image_len, NULL, &json, &error) == MOJIFOLIA_OK);
    assert(strstr(json, "\"sections\""));
    mojifolia_string_free(json);

    assert(mojifolia_detect(engine, image, image_len, "{\"detection_max_side\":640}", &json, &error) == MOJIFOLIA_OK);
    assert(strstr(json, "\"regions\""));
    mojifolia_string_free(json);
    uint8_t white[32 * 32 * 3];
    memset(white, 255, sizeof white);
    assert(mojifolia_detect_rgb(engine, 32, 32, white, sizeof white, NULL, &json, &error) == MOJIFOLIA_OK);
    assert(strstr(json, "\"regions\": []"));
    mojifolia_string_free(json);
    assert(mojifolia_detect(NULL, image, image_len, NULL, &json, NULL) == MOJIFOLIA_USAGE);

    mojifolia_engine_free(engine);
    free(pdf);
    free(image);
    return 0;
}
