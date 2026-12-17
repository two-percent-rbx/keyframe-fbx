//! How Blender changes a node's name on import (`docs/mapping.md`, Names),
//! so that a name it made of an instance's can be told from a rename.

use sha1::{Digest, Sha1};

/// The longest name Blender's FBX importer keeps whole.
pub const IMPORT_LIMIT: usize = 63;
/// The longest name an object holds in Blender.
const OBJECT_LIMIT: usize = 255;

/// The node's name of an instance's: an FBX name can't hold a NUL, which
/// parts a node's name from its class.
pub fn node_name(name: &str) -> String {
    name.replace('\0', "_")
}

/// The name Blender gives an object created with an empty name.
const EMPTY_NAME: &str = "Object";

/// Whether Blender would change the node's name of an instance named `name`,
/// so that `roblox_name` has to hold it: where `is_shared`, another node of
/// its kind has the same name.
pub fn is_changed_by_blender(name: &str, is_shared: bool) -> bool {
    is_shared
        || name.is_empty()
        || name.len() > IMPORT_LIMIT
        || without_number(name) != name
        || name.contains('\0')
}

/// The name without the `.` and three or more digits Blender adds to make
/// one unique, where it has them. A node with no `roblox_name` has a name
/// that ends so only where Blender made it, as the writer gives `roblox_name`
/// to every instance whose own name ends so.
pub fn without_number(name: &str) -> &str {
    if let Some((stem, digits)) = name.rsplit_once('.')
        && digits.len() >= 3
        && digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return stem;
    }
    name
}

/// The first bytes of `name`, at most `limit`, cut on a character.
fn first_bytes(name: &str, limit: usize) -> &str {
    let mut end = limit.min(name.len());
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// The name Blender's FBX importer gives a name past 63 bytes: its first 55
/// bytes or fewer, `_` and seven hex digits of the SHA-1 of the whole
/// (`import_fbx.py`'s `validate_blend_names`).
pub fn import_cut(name: &[u8]) -> String {
    let hash: String = Sha1::digest(name)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()[..7]
        .to_owned();
    let mut length = 55;
    loop {
        let cut = format!(
            "{}_{hash}",
            String::from_utf8_lossy(&name[..length.min(name.len())])
        );
        if cut.len() <= IMPORT_LIMIT || length == 0 {
            return cut;
        }
        length -= 1;
    }
}

/// Whether Blender made the node's name `name` of the instance's name
/// `roblox_name`: it is that name, its first 255 or 63 bytes or the
/// importer's cut of it, each with `.` and digits after it or not, or with
/// the digits it ends in changed; `Object` for an empty name.
pub fn is_made_by_blender(name: &str, roblox_name: &str) -> bool {
    let whole = node_name(roblox_name);
    if whole.is_empty() {
        return without_number(name) == EMPTY_NAME;
    }
    let mut made = vec![
        whole.clone(),
        first_bytes(&whole, OBJECT_LIMIT).to_owned(),
        first_bytes(&whole, IMPORT_LIMIT).to_owned(),
    ];
    if whole.len() > IMPORT_LIMIT {
        made.push(import_cut(whole.as_bytes()));
    }
    // Blender numbers a name that already ends in a number from its stem:
    // `Copy.001` taken, it makes `Copy.002`.
    let stem = without_number(name);
    made.iter()
        .any(|made| name == made || stem == made || (stem != name && stem == without_number(made)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_is_cut_as_blender_cuts_it() {
        // Run in Blender 5.3 (docs/mapping.md, The Blender round trip): 40
        // é, 80 bytes, came back as 27 of them and `_bf062a6`.
        let name = "é".repeat(40);
        assert_eq!(
            import_cut(name.as_bytes()),
            format!("{}_bf062a6", "é".repeat(27))
        );
        let name = "a".repeat(70);
        let cut = import_cut(name.as_bytes());
        assert_eq!(cut.len(), 63);
        assert!(cut.starts_with(&"a".repeat(55)));
    }

    #[test]
    fn a_name_blender_made_is_told_from_a_rename() {
        assert!(is_made_by_blender("Door", "Door"));
        assert!(is_made_by_blender("Door.001", "Door"));
        assert!(is_made_by_blender("Door.1234", "Door"));
        assert!(!is_made_by_blender("Door.01", "Door"));
        assert!(!is_made_by_blender("Gate", "Door"));
        assert!(is_made_by_blender("a_b", "a\0b"));
        let long = "x".repeat(80);
        assert!(is_made_by_blender(&import_cut(long.as_bytes()), &long));
        assert!(is_made_by_blender(
            &format!("{}.002", import_cut(long.as_bytes())),
            &long
        ));
        assert!(!is_made_by_blender(&"x".repeat(62), &long));
        assert!(is_made_by_blender("Copy.002", "Copy.001"));
        assert!(!is_made_by_blender("Copy", "Copy.001"));
        assert!(is_made_by_blender("Object", ""));
        assert!(is_made_by_blender("Object.001", ""));
        assert!(!is_made_by_blender("Thing", ""));
    }

    #[test]
    fn roblox_name_is_written_where_blender_would_change_the_name() {
        assert!(!is_changed_by_blender("Door", false));
        assert!(is_changed_by_blender("Door", true));
        assert!(is_changed_by_blender("Door.001", false));
        assert!(is_changed_by_blender("Door.1234", false));
        assert!(!is_changed_by_blender("Door.01", false));
        assert!(is_changed_by_blender("", false));
        assert!(is_changed_by_blender(&"x".repeat(64), false));
        assert!(!is_changed_by_blender(&"x".repeat(63), false));
        assert!(is_changed_by_blender("a\0b", false));
    }
}
