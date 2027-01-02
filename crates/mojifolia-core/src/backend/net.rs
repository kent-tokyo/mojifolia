//! A model as RTen runs it, except for the convolutions that [`Conv`] runs
//! faster and, on large inputs, the operators of [`Wide`]. The ONNX graph is cut around those, and each piece in between is
//! loaded as a model of its own.

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;
use rten::{Value, ValueOrView};
use rten_onnx::onnx::{
    AttributeProto, DataType, GraphProto, ModelProto, NodeProto, TensorProto, ValueInfoProto,
};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView, Tensor};

use super::conv::Conv;
use super::head;
use super::ops::Wide;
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
    Own(Own),
}

/// An operator that is run here and not by RTen.
enum Own {
    Conv(Conv),
    Wide(Wide),
    /// The bias and softmax of a recognizer, with the bias.
    Head(Vec<f32>),
}

fn load_model(bytes: Vec<u8>) -> Result<rten::Model, Error> {
    rten::Model::load(bytes).map_err(|e| Error::UnsupportedModel(e.to_string()))
}

impl Net {
    /// Load an ONNX model. A graph that cannot be cut is run as it is.
    pub fn load(bytes: Vec<u8>) -> Result<Self, Error> {
        Self::cut(bytes, false)
    }

    /// Like [`Net::load`], for a model whose inputs are as large as a page.
    pub fn load_wide(bytes: Vec<u8>) -> Result<Self, Error> {
        Self::cut(bytes, true)
    }

    fn cut(bytes: Vec<u8>, wide: bool) -> Result<Self, Error> {
        let parsed = ModelProto::parse_buf(&bytes).ok();
        if let Some(net) = parsed.and_then(|model| split(model, wide)) {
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
            if let Op::Own(Own::Head(bias)) = &step.op {
                // The table is large: take it over when no later step reads it.
                let (from, to) = (step.inputs[0], step.outputs[0]);
                let value = if step.done.contains(&from) {
                    values[from].take()
                } else {
                    values[from].as_ref().map(|v| v.as_view().to_owned())
                };
                let table: Tensor<f32> = value
                    .ok_or_else(missing)?
                    .try_into()
                    .map_err(|_| Error::UnsupportedModel("output is not a float tensor".into()))?;
                values[to] = Some(Value::from(softmax(table, bias)?));
                continue;
            }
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
                        .run(inputs, model.output_ids(), super::run_options())
                        .map_err(|e| Error::Inference(e.to_string()))?
                }
                Op::Own(own) => {
                    let views = inputs
                        .iter()
                        .map(|value| {
                            value
                                .as_view()
                                .try_into()
                                .ok()
                                .and_then(|v: rten_tensor::TensorView<f32>| v.try_into().ok())
                        })
                        .collect::<Option<Vec<NdTensorView<f32, 4>>>>()
                        .ok_or_else(|| {
                            Error::UnsupportedModel("operator input is not 4D float".into())
                        })?;
                    let out = match own {
                        Own::Conv(conv) => conv.run(views[0]),
                        Own::Wide(op) => op.run(&views),
                        // Handled above.
                        Own::Head(_) => None,
                    }
                    .ok_or_else(|| {
                        Error::UnsupportedModel("operator input has a wrong shape".into())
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

/// A softmax over the last axis of `table` after `bias` is added to it.
fn softmax(table: Tensor<f32>, bias: &[f32]) -> Result<Tensor<f32>, Error> {
    let shape = table.shape().to_vec();
    if shape.last() != Some(&bias.len()) || bias.is_empty() {
        return Err(Error::UnsupportedModel(
            "operator input has a wrong shape".into(),
        ));
    }
    let mut data = table.into_data();
    super::pool().run(|| head::add_softmax(&mut data, bias));
    Ok(Tensor::from_data(&shape, data))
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

/// A node of the graph that is run here. A batch normalization that follows
/// a convolution is folded into its weights.
struct Taken {
    op: Own,
    inputs: Vec<String>,
    output: String,
    nodes: usize,
}

/// A node that [`Wide`] takes over. `makers` is the operator that makes each
/// value.
fn take_wide(
    node: &NodeProto,
    constants: &HashMap<&str, &TensorProto>,
    makers: &HashMap<&str, &str>,
) -> Option<Taken> {
    let computed = node
        .input
        .iter()
        .all(|n| !n.is_empty() && !constants.contains_key(n.as_str()));
    if !computed || node.output.len() != 1 {
        return None;
    }
    let op = match node.op_type.as_deref()? {
        "Add" if node.input.len() == 2 => Wide::Add,
        // Only the channel weights of a squeeze and excitation block: other
        // products are parts of an activation that RTen runs as one.
        "Mul" if node.input.len() == 2 => {
            let weights = |n: &String| makers.get(n.as_str()) == Some(&"HardSigmoid");
            node.input.iter().any(weights).then_some(Wide::Mul)?
        }
        "Concat" if attribute(node, "axis").and_then(|a| a.i) == Some(1) => Wide::Concat,
        "MaxPool" => {
            let same = attribute(node, "auto_pad").and_then(|a| a.s.as_deref());
            let plain = ints(node, "kernel_shape", &[])? == [2, 2]
                && ints(node, "strides", &[1, 1])? == [1, 1]
                && ints(node, "dilations", &[1, 1])? == [1, 1]
                && same == Some("SAME_UPPER");
            plain.then_some(Wide::MaxPool)?
        }
        _ => return None,
    };
    Some(Taken {
        op: Own::Wide(op),
        inputs: node.input.clone(),
        output: node.output[0].clone(),
        nodes: 1,
    })
}

/// `Add` of a bias, followed by a softmax over the same axis.
fn take_head(
    nodes: &[&NodeProto],
    constants: &HashMap<&str, &TensorProto>,
    uses: &HashMap<&str, usize>,
) -> Option<Taken> {
    let add = nodes[0];
    if add.op_type.as_deref() != Some("Add") || add.input.len() != 2 || add.output.len() != 1 {
        return None;
    }
    let bias = *constants.get(add.input[1].as_str())?;
    if bias.dims.len() != 1 || constants.contains_key(add.input[0].as_str()) {
        return None;
    }
    // A bias in another form, as in the float16 models of the web package, is
    // left to RTen.
    let bias = floats(bias)?;
    let mut output = &add.output[0];
    // `taken` counts the `Add` and the node itself.
    for (taken, node) in (2..).zip(&nodes[1..]) {
        let single = node.input.first() == Some(output)
            && node.output.len() == 1
            && uses.get(output.as_str()) == Some(&1);
        if !single {
            return None;
        }
        output = &node.output[0];
        match node.op_type.as_deref()? {
            "Identity" => {}
            "Softmax" => {
                let axis = attribute(node, "axis").and_then(|a| a.i);
                return matches!(axis, Some(2 | -1)).then(|| Taken {
                    op: Own::Head(bias.clone()),
                    inputs: vec![add.input[0].clone()],
                    output: output.clone(),
                    nodes: taken,
                });
            }
            _ => return None,
        }
    }
    None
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
        op: Own::Conv(conv),
        inputs: vec![node.input.first()?.clone()],
        output,
        nodes: taken,
    })
}

/// A part of the graph before it is built: RTen nodes or a node run here.
enum Part<'a> {
    Graph(Vec<&'a NodeProto>),
    Own(Own, Vec<String>, String),
}

impl Part<'_> {
    /// Names read from outside the part and names it makes.
    fn names(&self, constants: &HashMap<&str, &TensorProto>) -> (Vec<&str>, Vec<&str>) {
        match self {
            Part::Own(_, inputs, output) => {
                (inputs.iter().map(String::as_str).collect(), vec![output])
            }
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

/// `None` if there is nothing to take over, or if the graph is not of the
/// plain form that can be cut.
fn split(model: ModelProto, wide: bool) -> Option<Net> {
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

    let makers: HashMap<&str, &str> = nodes
        .iter()
        .flat_map(|n| {
            let op = n.op_type.as_deref().unwrap_or_default();
            n.output.iter().map(move |o| (o.as_str(), op))
        })
        .collect();

    let mut parts: Vec<Part> = Vec::new();
    let mut at = 0;
    let mut taken = 0;
    while at < nodes.len() {
        let head = take_head(&nodes[at..], &constants, &uses);
        let own = head
            .or_else(|| take(&nodes[at..], &constants, &uses))
            .or_else(|| {
                wide.then(|| take_wide(nodes[at], &constants, &makers))
                    .flatten()
            });
        if let Some(t) = own {
            parts.push(Part::Own(t.op, t.inputs, t.output));
            taken += 1;
            at += t.nodes;
        } else {
            match parts.last_mut() {
                Some(Part::Graph(part)) => part.push(nodes[at]),
                _ => parts.push(Part::Graph(vec![nodes[at]])),
            }
            at += 1;
        }
    }
    if taken == 0 {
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
        Own(Own),
    }
    let mut built = Vec::with_capacity(parts.len());
    for (((part, (inputs, outputs, kept)), done), read) in
        parts.into_iter().zip(wiring).zip(done).zip(reads)
    {
        let op = match part {
            Part::Own(own, ..) => Built::Own(own),
            Part::Graph(nodes) => {
                let read: Vec<&str> = read.iter().map(String::as_str).collect();
                let kept: Vec<&str> = kept.iter().map(String::as_str).collect();
                Built::Graph(piece(&model, graph, &constants, &nodes, &read, &kept)?)
            }
        };
        built.push((op, inputs, outputs, done));
    }
    let steps = super::pool().run(|| {
        built
            .into_par_iter()
            .map(|(op, inputs, outputs, done)| {
                let op = match op {
                    Built::Own(own) => Op::Own(own),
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

    use super::{load_model, Net, Op, Own};

    /// Every downloaded model gives what RTen alone gives, up to rounding.
    #[test]
    #[ignore = "needs the downloaded models"]
    fn real_models_match_rten() {
        let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models");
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
            // Only the detector is loaded wide.
            let mut nets = vec![Net::load(bytes.clone()).unwrap()];
            if name.contains("_det_") {
                nets.push(Net::load_wide(bytes).unwrap());
            }
            for net in nets {
                let convolutions = net
                    .steps
                    .iter()
                    .filter(|s| matches!(s.op, Op::Own(Own::Conv(_))))
                    .count();
                assert!(convolutions > 0, "{name} was not cut");
                let own = net.steps.iter().filter(|s| matches!(s.op, Op::Own(_)));
                let own = own.count();
                let out = net.run(input.clone()).unwrap();
                assert_eq!(out.shape(), expected.shape(), "{name}");
                let worst = out
                    .iter()
                    .zip(expected.iter())
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                println!("{name}: {own} operators here, worst difference {worst}");
                assert!(worst < 1e-2, "{name} differs by {worst}");
            }
        }
    }
}
