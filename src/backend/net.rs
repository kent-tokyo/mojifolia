//! A model as RTen runs it, except for the convolutions that [`Conv`] runs
//! faster. The ONNX graph is cut around those, and each piece in between is
//! loaded as a model of its own.

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;
use rten::{Value, ValueOrView};
use rten_onnx::onnx::{
    AttributeProto, DataType, GraphProto, ModelProto, NodeProto, TensorProto, ValueInfoProto,
};
use rten_tensor::{NdTensor, NdTensorView, Tensor};

use super::conv::Conv;
use crate::Error;

pub(crate) struct Net {
    steps: Vec<Step>,
    /// Number of values passed between steps. Value 0 is the input.
    slots: usize,
    output: usize,
}

struct Step {
    inputs: Vec<usize>,
    outputs: Vec<usize>,
    op: Op,
    /// Values that no later step reads.
    done: Vec<usize>,
}

enum Op {
    Graph(Box<rten::Model>),
    Conv(Conv),
}

fn load_model(bytes: Vec<u8>) -> Result<rten::Model, Error> {
    rten::Model::load(bytes).map_err(|e| Error::UnsupportedModel(e.to_string()))
}

impl Net {
    /// Load an ONNX model. A graph that cannot be cut is run as it is.
    pub fn load(bytes: Vec<u8>) -> Result<Self, Error> {
        if let Some(net) = ModelProto::parse_buf(&bytes).ok().and_then(split) {
            return Ok(net);
        }
        Ok(Self::whole(load_model(bytes)?))
    }

    fn whole(model: rten::Model) -> Self {
        Self {
            steps: vec![Step {
                inputs: vec![0],
                outputs: vec![1],
                op: Op::Graph(Box::new(model)),
                done: Vec::new(),
            }],
            slots: 2,
            output: 1,
        }
    }

    /// Run a model with one input and one float output.
    pub fn run(&self, input: NdTensor<f32, 4>) -> Result<Tensor<f32>, Error> {
        let input = Value::from(Tensor::<f32>::from(input));
        let mut values: Vec<Option<Value>> = (0..self.slots).map(|_| None).collect();
        values[0] = Some(input);
        let missing = || Error::Inference("a model value is missing".into());
        for step in &self.steps {
            let inputs = step
                .inputs
                .iter()
                .map(|&i| values[i].as_ref().ok_or_else(missing))
                .collect::<Result<Vec<_>, _>>()?;
            let outputs = match &step.op {
                Op::Graph(model) => {
                    let inputs = model
                        .input_ids()
                        .iter()
                        .zip(inputs)
                        .map(|(&id, value)| (id, ValueOrView::from(value.as_view())))
                        .collect();
                    model
                        .run(inputs, model.output_ids(), None)
                        .map_err(|e| Error::Inference(e.to_string()))?
                }
                Op::Conv(conv) => {
                    let view: NdTensorView<f32, 4> = inputs[0]
                        .as_view()
                        .try_into()
                        .ok()
                        .and_then(|v: rten_tensor::TensorView<f32>| v.try_into().ok())
                        .ok_or_else(|| {
                            Error::UnsupportedModel("convolution input is not 4D float".into())
                        })?;
                    let out = conv.run(view).ok_or_else(|| {
                        Error::UnsupportedModel("convolution input has a wrong shape".into())
                    })?;
                    vec![Value::from(Tensor::<f32>::from(out))]
                }
            };
            for (&slot, value) in step.outputs.iter().zip(outputs) {
                values[slot] = Some(value);
            }
            for &slot in &step.done {
                values[slot] = None;
            }
        }
        values[self.output]
            .take()
            .ok_or_else(missing)?
            .try_into()
            .map_err(|_| Error::UnsupportedModel("output is not a float tensor".into()))
    }
}

/// Constant tensors of a graph by name.
fn constants(graph: &GraphProto) -> HashMap<&str, &TensorProto> {
    let initializers = graph
        .initializer
        .iter()
        .filter_map(|t| Some((t.name.as_deref()?, t)));
    let nodes = graph
        .node
        .iter()
        .filter(|n| n.op_type.as_deref() == Some("Constant"))
        .filter_map(|n| {
            let tensor = attribute(n, "value")?.t.as_ref()?;
            Some((n.output.first()?.as_str(), tensor))
        });
    initializers.chain(nodes).collect()
}

fn attribute<'a>(node: &'a NodeProto, name: &str) -> Option<&'a AttributeProto> {
    node.attribute
        .iter()
        .find(|a| a.name.as_deref() == Some(name))
}

fn ints(node: &NodeProto, name: &str, default: &[i64]) -> Option<Vec<usize>> {
    let values = attribute(node, name).map_or(default, |a| &a.ints);
    values.iter().map(|&v| usize::try_from(v).ok()).collect()
}

/// The values of a float tensor stored in the model file.
fn floats(tensor: &TensorProto) -> Option<Vec<f32>> {
    if tensor.data_type != Some(DataType::FLOAT) {
        return None;
    }
    let values: Vec<f32> = match &tensor.raw_data {
        Some(raw) => raw
            .borrow()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect(),
        None => tensor.float_data.clone(),
    };
    let len: i64 = tensor.dims.iter().product();
    (usize::try_from(len).ok()? == values.len()).then_some(values)
}

/// A convolution of the graph that [`Conv`] takes over, with a batch
/// normalization that follows it folded into its weights.
struct Taken {
    conv: Conv,
    input: String,
    output: String,
    nodes: usize,
}

fn take(
    nodes: &[&NodeProto],
    constants: &HashMap<&str, &TensorProto>,
    uses: &HashMap<&str, usize>,
) -> Option<Taken> {
    let node = nodes[0];
    if node.op_type.as_deref() != Some("Conv") || node.output.len() != 1 {
        return None;
    }
    let constant = |name: &String| floats(constants.get(name.as_str())?);
    let weight = *constants.get(node.input.get(1)?.as_str())?;
    let shape: [usize; 4] = weight
        .dims
        .iter()
        .map(|&d| usize::try_from(d).ok())
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()?;
    let mut weights = floats(weight)?;
    let mut bias = match node.input.get(2) {
        Some(name) if !name.is_empty() => Some(constant(name)?),
        _ => None,
    };
    if ints(node, "dilations", &[1, 1])? != [1, 1] {
        return None;
    }
    let groups = attribute(node, "group").map_or(Some(1), |a| a.i)?;
    let stride: [usize; 2] = ints(node, "strides", &[1, 1])?.try_into().ok()?;
    let [_, _, kh, kw] = shape;
    let pads: [usize; 4] = match attribute(node, "auto_pad").and_then(|a| a.s.as_deref()) {
        None | Some("NOTSET") => ints(node, "pads", &[0, 0, 0, 0])?.try_into().ok()?,
        Some("VALID") => [0; 4],
        // With a stride of one the padding does not depend on the input size.
        Some("SAME_UPPER") if stride == [1, 1] => [(kh - 1) / 2, (kw - 1) / 2, kh / 2, kw / 2],
        _ => return None,
    };

    let mut output = node.output[0].clone();
    let mut taken = 1;
    let next = nodes.get(1).filter(|n| {
        n.op_type.as_deref() == Some("BatchNormalization")
            && n.input.first() == Some(&output)
            && uses.get(output.as_str()) == Some(&1)
            && n.output.len() == 1
    });
    if let Some(norm) = next {
        let parts = norm.input.get(1..5)?;
        let parts = parts.iter().map(constant).collect::<Option<Vec<_>>>();
        if let Some(parts) = parts.filter(|p| p.iter().all(|v| v.len() == shape[0])) {
            let epsilon = attribute(norm, "epsilon").and_then(|a| a.f).unwrap_or(1e-5);
            let [scale, shift, mean, variance] = &parts[..] else {
                return None;
            };
            let per_channel = weights.len() / shape[0];
            let mut folded = bias.unwrap_or_else(|| vec![0.0; shape[0]]);
            for (c, w) in weights.chunks_exact_mut(per_channel).enumerate() {
                let factor = scale[c] / (variance[c] + epsilon).sqrt();
                w.iter_mut().for_each(|w| *w *= factor);
                folded[c] = (folded[c] - mean[c]) * factor + shift[c];
            }
            bias = Some(folded);
            output.clone_from(&norm.output[0]);
            taken = 2;
        }
    }
    let conv = Conv::new(
        &weights,
        shape,
        bias,
        usize::try_from(groups).ok()?,
        stride,
        pads,
    )?;
    Some(Taken {
        conv,
        input: node.input.first()?.clone(),
        output,
        nodes: taken,
    })
}

/// A part of the graph before it is built: RTen nodes or a taken convolution.
enum Part<'a> {
    Graph(Vec<&'a NodeProto>),
    Conv(Conv, String, String),
}

impl Part<'_> {
    /// Names read from outside the part and names it makes.
    fn names(&self, constants: &HashMap<&str, &TensorProto>) -> (Vec<&str>, Vec<&str>) {
        match self {
            Part::Conv(_, input, output) => (vec![input], vec![output]),
            Part::Graph(nodes) => {
                let made: Vec<&str> = nodes
                    .iter()
                    .flat_map(|n| &n.output)
                    .map(String::as_str)
                    .collect();
                let mut seen: HashSet<&str> = made.iter().copied().collect();
                let read = nodes
                    .iter()
                    .flat_map(|n| &n.input)
                    .map(String::as_str)
                    .filter(|&n| !n.is_empty() && !constants.contains_key(n) && seen.insert(n))
                    .collect();
                (read, made)
            }
        }
    }
}

/// Serialize the nodes of one part as a model of its own.
fn piece(
    model: &ModelProto,
    graph: &GraphProto,
    constants: &HashMap<&str, &TensorProto>,
    nodes: &[&NodeProto],
    inputs: &[&str],
    outputs: &[&str],
) -> Option<Vec<u8>> {
    let info = |name: &&str| {
        graph
            .input
            .iter()
            .chain(&graph.value_info)
            .find(|v| v.name.as_deref() == Some(name))
            .cloned()
            .unwrap_or_else(|| ValueInfoProto {
                name: Some((*name).to_owned()),
                r#type: None,
            })
    };
    let mut seen = HashSet::new();
    let initializer = nodes
        .iter()
        .flat_map(|n| &n.input)
        .filter(|n| seen.insert(n.as_str()))
        .filter_map(|n| {
            let mut tensor = (*constants.get(n.as_str())?).clone();
            tensor.name = Some(n.clone());
            Some(tensor)
        })
        .collect();
    let part = ModelProto {
        ir_version: model.ir_version,
        opset_import: model.opset_import.clone(),
        graph: Some(GraphProto {
            node: nodes.iter().map(|&n| n.clone()).collect(),
            initializer,
            input: inputs.iter().map(info).collect(),
            output: outputs.iter().map(info).collect(),
            value_info: graph.value_info.clone(),
        }),
        ..ModelProto::default()
    };
    part.write_buf().ok()
}

/// `None` if there is no convolution to take over, or if the graph is not of
/// the plain form that can be cut.
fn split(model: ModelProto) -> Option<Net> {
    let graph = model.graph.as_ref()?;
    // A subgraph could read values of the graph around it.
    if graph
        .node
        .iter()
        .any(|n| n.attribute.iter().any(|a| a.g.is_some()))
    {
        return None;
    }
    let constants = constants(graph);
    let mut free = graph.input.iter().filter_map(|v| {
        let name = v.name.as_deref()?;
        (!constants.contains_key(name)).then_some(name)
    });
    let input = free.next()?;
    let output = graph.output.first()?.name.as_deref()?;
    if free.next().is_some() || graph.output.len() != 1 {
        return None;
    }
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for name in graph.node.iter().flat_map(|n| &n.input) {
        *uses.entry(name).or_default() += 1;
    }
    let nodes: Vec<&NodeProto> = graph
        .node
        .iter()
        .filter(|n| n.op_type.as_deref() != Some("Constant"))
        .collect();

    let mut parts: Vec<Part> = Vec::new();
    let mut at = 0;
    let mut convolutions = 0;
    while at < nodes.len() {
        if let Some(t) = take(&nodes[at..], &constants, &uses) {
            parts.push(Part::Conv(t.conv, t.input, t.output));
            convolutions += 1;
            at += t.nodes;
        } else {
            match parts.last_mut() {
                Some(Part::Graph(part)) => part.push(nodes[at]),
                _ => parts.push(Part::Graph(vec![nodes[at]])),
            }
            at += 1;
        }
    }
    if convolutions == 0 {
        return None;
    }

    // Number the values that cross from one part to another.
    let mut last_read: HashMap<&str, usize> = HashMap::new();
    let names: Vec<_> = parts.iter().map(|p| p.names(&constants)).collect();
    for (i, (read, _)) in names.iter().enumerate() {
        for &name in read {
            last_read.insert(name, i);
        }
    }
    last_read.insert(output, parts.len());
    let mut slots: HashMap<&str, usize> = HashMap::from([(input, 0)]);
    let mut wiring = Vec::new();
    for (read, made) in &names {
        let inputs = read
            .iter()
            .map(|n| slots.get(n).copied())
            .collect::<Option<Vec<_>>>()?;
        let kept: Vec<&str> = made
            .iter()
            .copied()
            .filter(|n| last_read.contains_key(n))
            .collect();
        let outputs: Vec<usize> = kept
            .iter()
            .map(|&n| {
                let next = slots.len();
                *slots.entry(n).or_insert(next)
            })
            .collect();
        let kept: Vec<String> = kept.iter().map(|&n| n.to_owned()).collect();
        wiring.push((inputs, outputs, kept));
    }
    let count = slots.len();
    let output = *slots.get(output)?;
    let done: Vec<Vec<usize>> = (0..parts.len())
        .map(|i| {
            last_read
                .iter()
                .filter(|(_, &last)| last == i)
                .filter_map(|(name, _)| slots.get(name).copied())
                .collect()
        })
        .collect();

    // The parts borrow from `model`, so take what is needed before building.
    let reads: Vec<Vec<String>> = names
        .iter()
        .map(|(read, _)| read.iter().map(|&n| n.to_owned()).collect())
        .collect();
    drop(names);
    // Serialize the pieces one by one, as the parsed model cannot be shared
    // between threads, then load them at once: that is most of the cost.
    enum Built {
        Graph(Vec<u8>),
        Conv(Conv),
    }
    let mut built = Vec::with_capacity(parts.len());
    for (((part, (inputs, outputs, kept)), done), read) in
        parts.into_iter().zip(wiring).zip(done).zip(reads)
    {
        let op = match part {
            Part::Conv(conv, ..) => Built::Conv(conv),
            Part::Graph(nodes) => {
                let read: Vec<&str> = read.iter().map(String::as_str).collect();
                let kept: Vec<&str> = kept.iter().map(String::as_str).collect();
                Built::Graph(piece(&model, graph, &constants, &nodes, &read, &kept)?)
            }
        };
        built.push((op, inputs, outputs, done));
    }
    let steps = rten::thread_pool().run(|| {
        built
            .into_par_iter()
            .map(|(op, inputs, outputs, done)| {
                let op = match op {
                    Built::Conv(conv) => Op::Conv(conv),
                    Built::Graph(bytes) => Op::Graph(Box::new(load_model(bytes).ok()?)),
                };
                Some(Step {
                    inputs,
                    outputs,
                    op,
                    done,
                })
            })
            .collect::<Option<Vec<_>>>()
    })?;
    Some(Net {
        steps,
        slots: count,
        output,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rten_tensor::prelude::*;
    use rten_tensor::NdTensor;

    use super::{load_model, Net, Op};

    /// Every downloaded model gives what RTen alone gives, up to rounding.
    #[test]
    #[ignore = "needs the models of scripts/fetch-models.sh"]
    fn real_models_match_rten() {
        let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("models");
        for (name, shape) in [
            ("PP-OCRv5_mobile_det_onnx", [1, 3, 160, 224]),
            ("PP-OCRv6_small_det_onnx", [1, 3, 160, 224]),
            ("PP-OCRv5_mobile_rec_onnx", [1, 3, 48, 200]),
            ("PP-OCRv6_small_rec_onnx", [1, 3, 48, 200]),
            ("korean_PP-OCRv5_mobile_rec_onnx", [1, 3, 48, 320]),
        ] {
            let bytes = std::fs::read(models.join(name).join("inference.onnx")).unwrap();
            let len: usize = shape.iter().product();
            let input = NdTensor::from_data(
                shape,
                (0..len)
                    .map(|i| (i % 37) as f32 / 18.0 - 1.0)
                    .collect::<Vec<f32>>(),
            );
            let expected = Net::whole(load_model(bytes.clone()).unwrap())
                .run(input.clone())
                .unwrap();
            let net = Net::load(bytes).unwrap();
            let convolutions = net
                .steps
                .iter()
                .filter(|s| matches!(s.op, Op::Conv(_)))
                .count();
            assert!(convolutions > 0, "{name} was not cut");
            let out = net.run(input).unwrap();
            assert_eq!(out.shape(), expected.shape(), "{name}");
            let worst = out
                .iter()
                .zip(expected.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            println!("{name}: {convolutions} convolutions, worst difference {worst}");
            assert!(worst < 1e-2, "{name} differs by {worst}");
        }
    }
}
