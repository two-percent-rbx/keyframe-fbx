//! A writer for the node tree of a binary FBX 7.4 file, as Blender writes
//! one: 32-bit node offsets, arrays over 128 bytes zlib-compressed, and
//! Blender's fixed file id, creation time and footer, which the FBX SDK
//! checks against each other.

use flate2::{Compression, write::ZlibEncoder};
use std::io::Write;

pub const VERSION: u32 = 7400;
const MAGIC: &[u8] = b"Kaydara FBX Binary  \x00\x1a\x00";
/// A node list ends with an empty node record: three offsets and a name
/// length, all zero.
const SENTINEL: [u8; 13] = [0; 13];
const COMPRESS_OVER: usize = 128;
/// The file id and creation time Blender writes in every file, which go with
/// the footer's id.
pub const FILE_ID: [u8; 16] = *b"\x28\xb3\x2a\xeb\xb6\x24\xcc\xc2\xbf\xc8\xb0\x2a\xa9\x2b\xfc\xf1";
pub const CREATION_TIME: &str = "1970-01-01 10:00:00:000";
const FOOTER_ID: [u8; 16] = *b"\xfa\xbc\xab\x09\xd0\xc8\xd4\x66\xb1\x76\xfb\x83\x1c\xf7\x26\x7e";
const FOOTER_MAGIC: [u8; 16] = *b"\xf8\x5a\x8c\x6a\xde\xf5\xd9\x7e\xec\xe9\x0c\xe3\x75\x8f\x29\x0b";

#[derive(Debug, Clone)]
pub enum Value {
    Bool(bool),
    I32(i32),
    I64(i64),
    F64(f64),
    String(Vec<u8>),
    Raw(Vec<u8>),
    I32Array(Vec<i32>),
    I64Array(Vec<i64>),
    F32Array(Vec<f32>),
    F64Array(Vec<f64>),
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Value::String(value.as_bytes().to_vec())
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Value::I32(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Value::I64(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Value::F64(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Value::Bool(value)
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: &'static str,
    pub props: Vec<Value>,
    pub children: Vec<Node>,
    /// Whether the node ends in an empty child block, the sentinel alone,
    /// with no children: Blender writes an `AnimationLayer` so (`{ }` in
    /// ASCII), and Studio's 3D Importer finds no animation in a file whose
    /// layer has no block.
    pub empty_block: bool,
}

impl Node {
    pub fn new(name: &'static str, props: Vec<Value>) -> Self {
        Node {
            name,
            props,
            children: Vec::new(),
            empty_block: false,
        }
    }

    /// The node ending in an empty child block (`empty_block`).
    pub fn with_empty_block(mut self) -> Self {
        self.empty_block = true;
        self
    }

    pub fn with(mut self, child: Node) -> Self {
        self.children.push(child);
        self
    }

    pub fn with_children(mut self, children: impl IntoIterator<Item = Node>) -> Self {
        self.children.extend(children);
        self
    }
}

/// Writes the top-level nodes as a binary FBX file.
pub fn write(nodes: &[Node]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    for node in nodes {
        write_node(&mut out, node);
    }
    out.extend_from_slice(&SENTINEL);

    out.extend_from_slice(&FOOTER_ID);
    out.extend_from_slice(&[0; 4]);
    // Padding to the next 16 bytes, a whole 16 when already there.
    let padding = 16 - out.len() % 16;
    out.extend(std::iter::repeat_n(0, padding));
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&[0; 120]);
    out.extend_from_slice(&FOOTER_MAGIC);
    out
}

fn write_node(out: &mut Vec<u8>, node: &Node) {
    let start = out.len();
    out.extend_from_slice(&[0; 12]);
    out.push(u8::try_from(node.name.len()).expect("an FBX node name is under 256 bytes"));
    out.extend_from_slice(node.name.as_bytes());
    let props_start = out.len();
    for value in &node.props {
        write_value(out, value);
    }
    let props_len = out.len() - props_start;
    for child in &node.children {
        write_node(out, child);
    }
    // A node with children ends its list with the sentinel, and so does one
    // with nothing in it, as the FBX SDK writes it, and one written with an
    // empty block.
    if !node.children.is_empty() || node.props.is_empty() || node.empty_block {
        out.extend_from_slice(&SENTINEL);
    }
    let end = u32::try_from(out.len()).expect("an FBX 7.4 file is under 4 GB");
    out[start..start + 4].copy_from_slice(&end.to_le_bytes());
    out[start + 4..start + 8].copy_from_slice(&(node.props.len() as u32).to_le_bytes());
    out[start + 8..start + 12].copy_from_slice(&(props_len as u32).to_le_bytes());
}

fn write_value(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Bool(value) => {
            out.push(b'C');
            out.push(u8::from(*value));
        }
        Value::I32(value) => {
            out.push(b'I');
            out.extend_from_slice(&value.to_le_bytes());
        }
        Value::I64(value) => {
            out.push(b'L');
            out.extend_from_slice(&value.to_le_bytes());
        }
        Value::F64(value) => {
            out.push(b'D');
            out.extend_from_slice(&value.to_le_bytes());
        }
        Value::String(bytes) | Value::Raw(bytes) => {
            out.push(if matches!(value, Value::String(_)) {
                b'S'
            } else {
                b'R'
            });
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        Value::I32Array(values) => write_array(
            out,
            b'i',
            values.len(),
            values.iter().flat_map(|v| v.to_le_bytes()),
        ),
        Value::I64Array(values) => write_array(
            out,
            b'l',
            values.len(),
            values.iter().flat_map(|v| v.to_le_bytes()),
        ),
        Value::F32Array(values) => write_array(
            out,
            b'f',
            values.len(),
            values.iter().flat_map(|v| v.to_le_bytes()),
        ),
        Value::F64Array(values) => write_array(
            out,
            b'd',
            values.len(),
            values.iter().flat_map(|v| v.to_le_bytes()),
        ),
    }
}

fn write_array(out: &mut Vec<u8>, code: u8, len: usize, bytes: impl Iterator<Item = u8>) {
    let bytes: Vec<u8> = bytes.collect();
    out.push(code);
    out.extend_from_slice(&(len as u32).to_le_bytes());
    if bytes.len() > COMPRESS_OVER {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&bytes)
            .expect("writing to a Vec doesn't fail");
        let compressed = encoder.finish().expect("writing to a Vec doesn't fail");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&compressed);
    } else {
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{self, Property};

    #[test]
    fn the_reader_reads_what_is_written() {
        let nodes = [
            Node::new("Empty", vec![]),
            Node::new(
                "Values",
                vec![1i32.into(), 2i64.into(), 0.5f64.into(), "text".into()],
            )
            .with(Node::new(
                "Big",
                vec![Value::F32Array((0..100).map(|i| i as f32).collect())],
            ))
            .with(Node::new("Small", vec![Value::I64Array(vec![1, 2, 3])])),
        ];
        let data = write(&nodes);
        let read = reader::read(&data).unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].name, "Empty");
        let values = &read[1];
        assert!(matches!(values.props[0], Property::I32(1)));
        assert!(matches!(values.props[1], Property::I64(2)));
        assert!(matches!(values.props[3].as_bytes(), Some(b"text")));
        match &values.children[0].props[0] {
            Property::F32Array(values) => assert_eq!(values[99], 99.0),
            other => panic!("{other:?}"),
        }
        match &values.children[1].props[0] {
            Property::I64Array(values) => assert_eq!(values, &[1, 2, 3]),
            other => panic!("{other:?}"),
        }
        assert!(data.ends_with(&FOOTER_MAGIC));
    }

    #[test]
    fn a_node_written_with_an_empty_block_ends_in_the_sentinel_alone() {
        let props = || vec![1i64.into(), "Layer\0\x01AnimLayer".into(), "".into()];
        let plain = write(&[Node::new("AnimationLayer", props())]);
        let blocked = write(&[Node::new("AnimationLayer", props()).with_empty_block()]);
        // The record's end offset is past its properties and the 13 zero
        // bytes of the empty block.
        let start = MAGIC.len() + 4;
        let end = u32::from_le_bytes(blocked[start..start + 4].try_into().unwrap()) as usize;
        let props_len =
            u32::from_le_bytes(blocked[start + 8..start + 12].try_into().unwrap()) as usize;
        let props_end = start + 13 + "AnimationLayer".len() + props_len;
        assert_eq!(end, props_end + SENTINEL.len());
        assert_eq!(blocked[props_end..end], SENTINEL);
        let plain_end = u32::from_le_bytes(plain[start..start + 4].try_into().unwrap()) as usize;
        assert_eq!(plain_end, props_end);
        let read = reader::read(&blocked).unwrap();
        assert!(read[0].children.is_empty());
    }
}
