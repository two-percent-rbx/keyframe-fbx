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

    // The counts the file states: each family's header against its rows, and
    // the summary against the whole.
    let mut total = [0usize; 3];
    let mut family: Option<(String, Vec<usize>, [usize; 3])> = None;
    let check = |family: Option<(String, Vec<usize>, [usize; 3])>| {
        if let Some((name, stated, found)) = family {
            assert_eq!(stated, found, "{name}'s header counts its rows wrongly");
        }
    };
    for line in table.lines() {
        if let Some(name) = line.strip_prefix("### ") {
            check(family.take());
            family = Some((name.to_owned(), Vec::new(), [0; 3]));
        } else if let Some((name, stated, _)) = &mut family
            && line.contains(" classes: ")
        {
            let numbers: Vec<usize> = line
                .split(|c: char| !c.is_ascii_digit())
                .filter_map(|number| number.parse().ok())
                .collect();
            assert_eq!(numbers.len(), 4, "{name}'s header: {line}");
            assert_eq!(numbers[0], numbers[1..].iter().sum::<usize>(), "{line}");
            stated.extend(&numbers[1..]);
        } else if line.starts_with("| `")
            && let Some((name, _, found)) = &mut family
        {
            let cells: Vec<&str> = line.split('|').collect();
            let count = cells[1].split('`').skip(1).step_by(2).count();
            let kind = match cells[2].trim() {
                form if form.starts_with("native, built") => 0,
                form if form.starts_with("native, planned") => 1,
                "generic only" => 2,
                form => panic!("{name}: the native form {form:?}"),
            };
            found[kind] += count;
            total[kind] += count;
        }
    }
    check(family.take());
    let summary = |form: &str| -> usize {
        document
            .lines()
            .find_map(|line| line.strip_prefix(&format!("| {form} | ")))
            .and_then(|rest| rest.trim_end_matches(" |").trim().parse().ok())
            .unwrap_or_else(|| panic!("the summary has no row for {form}"))
    };
    assert_eq!(
        [
            summary("built"),
            summary("planned"),
            summary("generic only")
        ],
        total
    );
    assert_eq!(total.iter().sum::<usize>(), creatable.len());
}
