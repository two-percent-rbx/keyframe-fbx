//! `docs/classes.md` accounts for every class the database can create.

use rbx_reflection::ClassTag;
use std::collections::BTreeSet;

#[test]
fn the_class_table_lists_each_creatable_class_once() {
    let database = rbx_reflection_database::get_bundled();
    let has = |class: &rbx_reflection::ClassDescriptor, tag| class.tags.contains(&tag);
    let services = database
        .classes
        .values()
        .filter(|class| has(class, ClassTag::Service))
        .count();
    let not_creatable = database
        .classes
        .values()
        .filter(|class| has(class, ClassTag::NotCreatable))
        .count();
    let creatable: BTreeSet<&str> = database
        .classes
        .iter()
        .filter(|(_, class)| !has(class, ClassTag::Service) && !has(class, ClassTag::NotCreatable))
        .map(|(name, _)| name.as_ref())
        .collect();
    // The counts docs/classes.md and docs/mapping.md state.
    assert_eq!(database.classes.len(), 892);
    assert_eq!(services, 322);
    assert_eq!(not_creatable, 536);
    assert_eq!(creatable.len(), 348);
    assert_eq!(
        database
            .classes
            .values()
            .filter(|class| has(class, ClassTag::Service) && has(class, ClassTag::NotCreatable))
            .count(),
        314
    );

    let document = include_str!("../docs/classes.md").replace("\r\n", "\n");
    let table = document
        .split_once("\n## Every creatable class\n")
        .and_then(|(_, rest)| rest.split("\n## ").next())
        .expect("docs/classes.md has the section Every creatable class");
    let mut listed = Vec::new();
    for line in table.lines().filter(|line| line.starts_with("| `")) {
        let classes = line.split('|').nth(1).unwrap();
        listed.extend(classes.split('`').skip(1).step_by(2));
    }
    let unique: BTreeSet<&str> = listed.iter().copied().collect();
    assert_eq!(unique.len(), listed.len(), "a class is in the table twice");
    let missing: Vec<_> = creatable.difference(&unique).collect();
    let unknown: Vec<_> = unique.difference(&creatable).collect();
    assert!(missing.is_empty(), "not in docs/classes.md: {missing:?}");
    assert!(unknown.is_empty(), "not creatable classes: {unknown:?}");
}
