//! Reads a Roblox model file, binary or XML, and the properties of its
//! instances as Roblox loads them: a property a file leaves out, as a binary
//! file leaves out a Motor6D's `C1` at its default, has its class's default.

use super::math::Frame;
use anyhow::{Context, anyhow, bail};
use rbx_dom_weak::{
    Instance, WeakDom,
    types::{CFrame, Ref, Variant},
};
use rbx_reflection::{ClassDescriptor, ReflectionDatabase};

/// Reads a `.rbxm`, which starts with `<roblox!`, or else a `.rbxmx`, with
/// the reflection database `rbx_reflection_database` bundles, never a local
/// one (`docs/mapping.md`, Database versions).
pub fn read(data: &[u8]) -> anyhow::Result<WeakDom> {
    read_with(data, rbx_reflection_database::get_bundled())
}

/// Reads a model file as [`read`] does, with the reflection database
/// `database`.
pub fn read_with(data: &[u8], database: &ReflectionDatabase) -> anyhow::Result<WeakDom> {
    if data.starts_with(b"<roblox!") {
        return rbx_binary::Deserializer::new()
            .reflection_database(database)
            .deserialize(data)
            .context("Failed to read the binary model file");
    }
    let text = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let options = rbx_xml::DecodeOptions::new().reflection_database(database);
    // rbx_xml's error repeats its source, so only its message is kept.
    rbx_xml::from_reader(text, options).map_err(|error| {
        anyhow!("Failed to read the file as a model, binary (.rbxm) or XML (.rbxmx): {error}")
    })
}

/// Writes the instances `roots` of `dom` and all under them as a binary
/// model, with the bundled reflection database.
pub fn write_binary(dom: &WeakDom, roots: &[Ref]) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    rbx_binary::Serializer::new()
        .reflection_database(rbx_reflection_database::get_bundled())
        .serialize(&mut bytes, dom, roots)?;
    Ok(bytes)
}

/// Writes them as an XML model, with the bundled reflection database.
pub fn write_xml(dom: &WeakDom, roots: &[Ref]) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let options =
        rbx_xml::EncodeOptions::new().reflection_database(rbx_reflection_database::get_bundled());
    rbx_xml::to_writer(&mut bytes, dom, roots, options)?;
    Ok(bytes)
}

fn class(name: &str) -> Option<&'static ClassDescriptor<'static>> {
    rbx_reflection_database::get_bundled().classes.get(name)
}

/// Whether the instance's class is `ancestor` or inherits from it.
pub fn is_a(instance: &Instance, ancestor: &str) -> bool {
    let database = rbx_reflection_database::get_bundled();
    let (Some(descriptor), Some(ancestor)) = (class(&instance.class), class(ancestor)) else {
        return instance.class == ancestor;
    };
    database.has_superclass(descriptor, ancestor)
}

/// The property, or its class's default when the instance has none.
pub fn property<'a>(instance: &'a Instance, name: &str) -> Option<&'a Variant> {
    if let Some(value) = instance.properties.get(&name.into()) {
        return Some(value);
    }
    let database = rbx_reflection_database::get_bundled();
    let descriptor = class(&instance.class)?;
    database
        .superclasses_iter(descriptor)
        .find_map(|class| class.default_properties.get(name))
}

pub fn frame(instance: &Instance, name: &str) -> anyhow::Result<Frame> {
    match property(instance, name) {
        Some(Variant::CFrame(cframe)) => Ok(frame_of(cframe)),
        None => Ok(Frame::IDENTITY),
        Some(_) => bail!("{}'s {name} is not a CFrame", instance.name),
    }
}

pub fn frame_of(cframe: &CFrame) -> Frame {
    let row = |row: &rbx_dom_weak::types::Vector3| [row.x, row.y, row.z].map(f64::from);
    Frame {
        rotation: [
            row(&cframe.orientation.x),
            row(&cframe.orientation.y),
            row(&cframe.orientation.z),
        ],
        position: row(&cframe.position),
    }
}

/// A reference property, `None` when it is empty.
pub fn referent(instance: &Instance, name: &str) -> Option<Ref> {
    match property(instance, name) {
        Some(Variant::Ref(referent)) if referent.is_some() => Some(*referent),
        _ => None,
    }
}

pub fn number(instance: &Instance, name: &str) -> anyhow::Result<f64> {
    match property(instance, name) {
        Some(Variant::Float32(value)) => Ok((*value).into()),
        Some(Variant::Float64(value)) => Ok(*value),
        Some(Variant::Int32(value)) => Ok((*value).into()),
        Some(Variant::Int64(value)) => Ok(*value as f64),
        _ => bail!("{}'s {name} is not a number", instance.name),
    }
}

pub fn enum_value(instance: &Instance, name: &str) -> anyhow::Result<u32> {
    match property(instance, name) {
        Some(Variant::Enum(value)) => Ok(value.to_u32()),
        Some(Variant::EnumItem(item)) => Ok(item.value),
        _ => bail!("{}'s {name} is not an enum", instance.name),
    }
}

pub fn boolean(instance: &Instance, name: &str) -> anyhow::Result<bool> {
    match property(instance, name) {
        Some(Variant::Bool(value)) => Ok(*value),
        _ => bail!("{}'s {name} is not a bool", instance.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = r#"<roblox version="4"><Item class="Part" referent="0"><Properties><string name="Name">Handle</string></Properties></Item></roblox>"#;

    fn name_of(dom: &WeakDom) -> &str {
        &dom.get_by_ref(dom.root().children()[0]).unwrap().name
    }

    #[test]
    fn an_xml_model_may_start_with_a_declaration() {
        let text = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{MODEL}");
        assert_eq!(name_of(&read(text.as_bytes()).unwrap()), "Handle");
        let text = format!("\u{feff}{MODEL}");
        assert_eq!(name_of(&read(text.as_bytes()).unwrap()), "Handle");
    }

    #[test]
    fn what_is_no_model_is_refused() {
        assert!(read(b"not a model").is_err());
    }
}
