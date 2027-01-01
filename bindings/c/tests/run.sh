#!/bin/sh
# Build the C library and run the C test against the sample files.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root/bindings"
cargo build --release --locked -p mojifolia-capi
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cc -Wall -Wextra -Werror -Ic/include c/tests/test.c -o "$out/test" \
    -Ltarget/release -lmojifolia_c
# The same text as the command line tool.
"$root/bindings/tests/sample_pdf.py" "$out/text.pdf"
cd "$root"
LD_LIBRARY_PATH=bindings/target/release "$out/test" models/local-v6.toml \
    tests/fixtures/pages/ja.png "$out/text.pdf" >"$out/out.jsonl"
cargo run --release --locked --quiet -- read tests/fixtures/pages/ja.png \
    --models models/local-v6.toml --lang ja --format json >"$out/cli.json"
tail -n 1 "$out/out.jsonl" | cmp - "$out/cli.json"
echo "C API: ok"
