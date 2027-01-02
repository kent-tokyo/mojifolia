#!/usr/bin/env python3
"""Store the float32 weights of an ONNX model as float16, to halve the download.

    half-weights.py input.onnx output.onnx

RTen converts them back to float32 while loading. Only the standard library is
needed: the protobuf fields that lead to a tensor are rewritten and everything
else is copied.
"""
import struct
import sys

MIN_VALUES = 64
FLOAT, FLOAT16 = 1, 10


def varint(data, at):
    value = shift = 0
    while True:
        byte = data[at]
        value |= (byte & 0x7F) << shift
        at += 1
        if byte < 0x80:
            return value, at
        shift += 7


def encode(value):
    out = bytearray()
    while value >= 0x80:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def fields(data):
    """Each field as (number, wire type, value, encoded bytes)."""
    at = 0
    while at < len(data):
        start = at
        key, at = varint(data, at)
        number, wire = key >> 3, key & 7
        if wire == 0:
            value, at = varint(data, at)
        elif wire == 2:
            size, at = varint(data, at)
            value, at = data[at : at + size], at + size
        elif wire in (1, 5):
            size = 8 if wire == 1 else 4
            value, at = data[at : at + size], at + size
        else:
            raise ValueError(f"unsupported wire type {wire}")
        yield number, wire, value, data[start:at]


def message(number, body):
    return encode(number << 3 | 2) + encode(len(body)) + body


def tensor(data):
    """A TensorProto, converted if it holds enough float32 values."""
    parts = list(fields(data))
    if next((v for n, _, v, _ in parts if n == 2), None) != FLOAT:
        return data
    # raw_data, or float_data either packed or as single values.
    raw = b"".join(v for n, _, v, _ in parts if n in (4, 9))
    count = len(raw) // 4
    if count < MIN_VALUES:
        return data
    half = struct.pack(f"<{count}e", *struct.unpack(f"<{count}f", raw))
    kept = b"".join(e for n, _, _, e in parts if n not in (2, 4, 9))
    return kept + encode(2 << 3) + encode(FLOAT16) + message(9, half)


def rewrite(data, changes):
    """Apply `changes[number]` to the fields of that number."""
    return b"".join(
        message(n, changes[n](v)) if wire == 2 and n in changes else e
        for n, wire, v, e in fields(data)
    )


def attribute(data):
    return rewrite(data, {5: tensor})  # AttributeProto.t


def node(data):
    return rewrite(data, {5: attribute})  # NodeProto.attribute


def graph(data):
    return rewrite(data, {1: node, 5: tensor})  # node, initializer


def model(data):
    return rewrite(data, {7: graph})  # ModelProto.graph


if __name__ == "__main__":
    source, target = sys.argv[1:3]
    with open(source, "rb") as f:
        converted = model(f.read())
    with open(target, "wb") as f:
        f.write(converted)
