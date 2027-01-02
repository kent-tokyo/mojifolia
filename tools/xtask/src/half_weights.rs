//! Stores the float32 weights of an ONNX model as float16, to halve the
//! download. RTen converts them back to float32 while loading.
//!
//! The protobuf fields that lead to a tensor are rewritten and everything else
//! is copied.

use half::f16;

use crate::Result;

const MIN_VALUES: usize = 64;
const FLOAT: u64 = 1;
const FLOAT16: u64 = 10;

const VARINT: u64 = 0;
const BYTES: u64 = 2;

struct Field<'a> {
    number: u64,
    wire: u64,
    /// The value of a varint field.
    varint: u64,
    /// The content of any other field.
    body: &'a [u8],
    /// The whole field as it was encoded.
    encoded: &'a [u8],
}

fn take<'a>(data: &mut &'a [u8], size: usize) -> Result<&'a [u8]> {
    let (head, rest) = data.split_at_checked(size).ok_or("the model is cut off")?;
    *data = rest;
    Ok(head)
}

fn varint(data: &mut &[u8]) -> Result<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = take(data, 1)?[0];
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(value);
        }
    }
    Err("a number in the model is too long".into())
}

fn encode(mut value: u64, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn message(number: u64, body: &[u8], out: &mut Vec<u8>) {
    encode(number << 3 | BYTES, out);
    encode(body.len() as u64, out);
    out.extend(body);
}

fn fields(mut data: &[u8]) -> Result<Vec<Field<'_>>> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let start = data;
        let key = varint(&mut data)?;
        let (number, wire) = (key >> 3, key & 7);
        let (mut value, mut body): (u64, &[u8]) = (0, &[]);
        match wire {
            VARINT => value = varint(&mut data)?,
            1 => body = take(&mut data, 8)?,
            BYTES => {
                let size = varint(&mut data)?;
                body = take(&mut data, usize::try_from(size)?)?;
            }
            5 => body = take(&mut data, 4)?,
            _ => return Err(format!("unsupported wire type {wire}").into()),
        }
        out.push(Field {
            number,
            wire,
            varint: value,
            body,
            encoded: &start[..start.len() - data.len()],
        });
    }
    Ok(out)
}

/// A TensorProto, converted if it holds enough float32 values.
fn tensor(data: &[u8]) -> Result<Vec<u8>> {
    let parts = fields(data)?;
    if parts.iter().find(|f| f.number == 2).map(|f| f.varint) != Some(FLOAT) {
        return Ok(data.into());
    }
    // raw_data, or float_data either packed or as single values.
    let raw: Vec<u8> = parts
        .iter()
        .filter(|f| matches!(f.number, 4 | 9))
        .flat_map(|f| f.body)
        .copied()
        .collect();
    if raw.len() / 4 < MIN_VALUES {
        return Ok(data.into());
    }
    let mut halves = Vec::with_capacity(raw.len() / 2);
    for bytes in raw.as_chunks().0 {
        let value = f32::from_le_bytes(*bytes);
        let half = f16::from_f32(value);
        if value.is_finite() && !half.is_finite() {
            return Err(format!("the weight {value} does not fit in float16").into());
        }
        halves.extend(half.to_le_bytes());
    }
    let mut out = Vec::new();
    for f in parts.iter().filter(|f| !matches!(f.number, 2 | 4 | 9)) {
        out.extend(f.encoded);
    }
    encode(2 << 3, &mut out);
    encode(FLOAT16, &mut out);
    message(9, &halves, &mut out);
    Ok(out)
}

type Change = fn(&[u8]) -> Result<Vec<u8>>;

/// Apply the changes to the fields of their numbers.
fn rewrite(data: &[u8], changes: &[(u64, Change)]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    for f in fields(data)? {
        match changes.iter().find(|(number, _)| *number == f.number) {
            Some((number, change)) if f.wire == BYTES => {
                message(*number, &change(f.body)?, &mut out);
            }
            _ => out.extend(f.encoded),
        }
    }
    Ok(out)
}

/// A ModelProto.
pub fn convert(model: &[u8]) -> Result<Vec<u8>> {
    rewrite(model, &[(7, graph)]) // ModelProto.graph
}

fn graph(data: &[u8]) -> Result<Vec<u8>> {
    rewrite(data, &[(1, node), (5, tensor)]) // node, initializer
}

fn node(data: &[u8]) -> Result<Vec<u8>> {
    rewrite(data, &[(5, attribute)]) // NodeProto.attribute
}

fn attribute(data: &[u8]) -> Result<Vec<u8>> {
    rewrite(data, &[(5, tensor)]) // AttributeProto.t
}
