//! What a reflection database says of a class's properties, and the
//! `roblox_schema` list that carries the writer's to the reader
//! (`docs/mapping.md`, Database versions).

use super::encoding::{self, Type};
use anyhow::{Context, bail};
use rbx_reflection::{
    ClassDescriptor, PropertyKind, PropertyMigration, PropertySerialization, ReflectionDatabase,
};
use std::collections::BTreeMap;

/// The properties every instance has that the generic layer writes as no
/// custom property of their own: the node's name, `roblox_tags` and an
/// attribute's own custom property.
pub const SET_APART: [&str; 3] = ["Name", "Tags", "Attributes"];

/// A database's version, as `roblox_database` holds it: `0.728.0.7280895`.
pub fn version(database: &ReflectionDatabase) -> String {
    database
        .version
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

/// A version from `roblox_database`, compared as numbers.
pub fn parse_version(text: &str) -> Option<Vec<u32>> {
    text.split('.').map(|part| part.parse().ok()).collect()
}

/// What a database says of a property of a class.
pub enum Known<'db> {
    /// It is in a file, under the name `name`, the canonical one, as `ty`.
    Serialised {
        name: &'db str,
        ty: Type,
    },
    /// It is read into another property, as `rbx_binary` migrates it.
    Migrates(&'db PropertyMigration<'db>),
    /// The database knows it, and it isn't in a file.
    NotSerialised,
    Unknown,
}

pub fn class<'db>(
    database: &'db ReflectionDatabase<'db>,
    class: &str,
) -> Option<&'db ClassDescriptor<'db>> {
    database.classes.get(class)
}

/// Whether `class` is `ancestor` or inherits from it.
pub fn is_a(database: &ReflectionDatabase, class: &str, ancestor: &str) -> bool {
    let (Some(descriptor), Some(ancestor)) =
        (database.classes.get(class), database.classes.get(ancestor))
    else {
        return class == ancestor;
    };
    database.has_superclass(descriptor, ancestor)
}

pub fn lookup<'db>(database: &'db ReflectionDatabase<'db>, class: &str, name: &str) -> Known<'db> {
    let Some(descriptor) = database.classes.get(class) else {
        return Known::Unknown;
    };
    let Some((owner, mut property)) = database
        .superclasses_iter(descriptor)
        .find_map(|owner| Some((owner, owner.properties.get(name)?)))
    else {
        return Known::Unknown;
    };
    if let PropertyKind::Alias { alias_for } = &property.kind {
        match owner.properties.get(alias_for) {
            Some(canonical) => property = canonical,
            None => return Known::NotSerialised,
        }
    }
    let serialised_type = |data_type| match Type::of_data_type(data_type) {
        Ok(ty) => Known::Serialised {
            name: property.name,
            ty,
        },
        Err(_) => Known::NotSerialised,
    };
    match &property.kind {
        PropertyKind::Canonical {
            serialization: PropertySerialization::Serializes,
        } => serialised_type(&property.data_type),
        PropertyKind::Canonical {
            serialization: PropertySerialization::SerializesAs(serialised),
        } => match owner.properties.get(serialised) {
            Some(serialised) => serialised_type(&serialised.data_type),
            None => serialised_type(&property.data_type),
        },
        PropertyKind::Canonical {
            serialization: PropertySerialization::Migrate(migration),
        } => Known::Migrates(migration),
        _ => Known::NotSerialised,
    }
}

/// The properties a database serialises for a class, its superclasses'
/// included, by canonical name, each with its type in a file. Not
/// [`SET_APART`]'s.
pub fn serialised(database: &ReflectionDatabase, class: &str) -> BTreeMap<String, Type> {
    let mut properties = BTreeMap::new();
    let Some(descriptor) = database.classes.get(class) else {
        return properties;
    };
    for owner in database.superclasses_iter(descriptor) {
        for name in owner.properties.keys() {
            if SET_APART.contains(name) || properties.contains_key(*name) {
                continue;
            }
            if let Known::Serialised {
                name: canonical,
                ty,
            } = lookup(database, class, name)
                && canonical == *name
            {
                properties.insert((*name).to_owned(), ty);
            }
        }
    }
    properties
}

/// Each class's properties, as `roblox_schema` lists them.
pub type Schema = BTreeMap<String, BTreeMap<String, Type>>;

/// The `roblox_schema` text: an item for each class, its fields the class
/// name and then `name:Type` for each property.
pub fn write(schema: &Schema) -> String {
    encoding::write_items(schema.iter().map(|(class, properties)| {
        std::iter::once(class.clone()).chain(
            properties
                .iter()
                .map(|(name, ty)| format!("{name}:{}", ty.name())),
        )
    }))
}

pub fn read(text: &str) -> anyhow::Result<Schema> {
    let mut schema = Schema::new();
    for fields in encoding::read_items(text) {
        let Some((class, properties)) = fields.split_first() else {
            continue;
        };
        let mut listed = BTreeMap::new();
        for property in properties {
            let (name, ty) = property
                .split_once(':')
                .with_context(|| format!("{property:?} is not name:Type"))?;
            let Some(ty) = Type::parse(ty) else {
                bail!("{class}.{name} has the type {ty:?}, which rbx-fbx doesn't know");
            };
            listed.insert(name.to_owned(), ty);
        }
        schema.insert(class.clone(), listed);
    }
    Ok(schema)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_serialises_its_colour_as_bytes() {
        let database = rbx_reflection_database::get_bundled();
        let part = serialised(database, "Part");
        assert_eq!(
            part.get("Color").map(Type::name).as_deref(),
            Some("Color3uint8")
        );
        assert_eq!(part.get("Size").map(Type::name).as_deref(), Some("Vector3"));
        assert_eq!(
            part.get("Material").map(Type::name).as_deref(),
            Some("Enum.Material")
        );
        assert!(!part.contains_key("Name"));
        assert!(!part.contains_key("Position"));
    }

    #[test]
    fn the_schema_reads_back() {
        let database = rbx_reflection_database::get_bundled();
        let schema: Schema = ["Part", "Script", "Humanoid"]
            .into_iter()
            .map(|class| (class.to_owned(), serialised(database, class)))
            .collect();
        assert_eq!(read(&write(&schema)).unwrap(), schema);
    }

    #[test]
    fn the_version_is_written_as_roblox_numbers_it() {
        assert_eq!(
            version(rbx_reflection_database::get_bundled()),
            "0.728.0.7280895"
        );
        assert_eq!(parse_version("0.728.0.1"), Some(vec![0, 728, 0, 1]));
    }
}
