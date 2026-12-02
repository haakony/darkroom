//! Keywords, collections and stacks of a Lightroom catalog.

use crate::read::{CollectionKind, LrCatalog, LrCollection, LrKeyword, LrStack, query};
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) fn read(conn: &Connection, lr: &mut LrCatalog) -> Result<()> {
    let rows = query(
        conn,
        "SELECT id_local, id_global, name, parent FROM AgLibraryKeyword ORDER BY id_local",
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        },
    )?;
    // The keyword tree hangs off one hidden keyword with no name and no parent.
    let hidden: HashSet<i64> = rows
        .iter()
        .filter(|r| r.3.is_none() && r.2.as_deref().is_none_or(|n| n.trim().is_empty()))
        .map(|r| r.0)
        .collect();
    lr.keywords = rows
        .into_iter()
        .filter(|r| !hidden.contains(&r.0))
        .filter_map(|(id, uuid, name, parent)| {
            let name = name?.trim().to_owned();
            (!name.is_empty()).then_some(LrKeyword {
                id,
                uuid,
                name,
                parent: parent.filter(|p| !hidden.contains(p)),
            })
        })
        .collect();
    lr.image_keywords = query(
        conn,
        "SELECT image, tag FROM AgLibraryKeywordImage ORDER BY id_local",
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let smart: HashMap<i64, String> = query(
        conn,
        "SELECT collection, CAST(content AS TEXT) FROM AgLibraryCollectionContent
         WHERE owningModule = 'ag.library.smart_collection' AND content IS NOT NULL",
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?
    .into_iter()
    .collect();
    let all = query(
        conn,
        "SELECT id_local, name, parent, creationId, CAST(systemOnly AS INTEGER)
         FROM AgLibraryCollection ORDER BY id_local",
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                r.get::<_, Option<i64>>(4)?.unwrap_or(0),
            ))
        },
    )?;
    for (id, name, parent, creation, system) in all {
        let kind = match creation.as_str() {
            "com.adobe.ag.library.group" => CollectionKind::Set,
            "com.adobe.ag.library.collection" => CollectionKind::Manual,
            "com.adobe.ag.library.smart_collection" => CollectionKind::Smart,
            _ => {
                if system == 0 {
                    lr.other_collections.push(name);
                }
                continue;
            }
        };
        // System collections (the Quick Collection) are left out.
        if system != 0 {
            continue;
        }
        lr.collections.push(LrCollection {
            id,
            name,
            parent,
            kind,
            rules: smart.get(&id).cloned(),
        });
    }
    let kept: HashSet<i64> = lr.collections.iter().map(|c| c.id).collect();
    for c in &mut lr.collections {
        c.parent = c.parent.filter(|p| kept.contains(p));
    }
    lr.collection_images = query(
        conn,
        "SELECT collection, image, CAST(positionInCollection AS REAL) FROM AgLibraryCollectionImage
         ORDER BY collection, positionInCollection IS NULL,
                  CAST(positionInCollection AS REAL), id_local",
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<f64>>(2)?.unwrap_or(f64::MAX),
            ))
        },
    )?;

    let mut stacks: BTreeMap<i64, LrStack> = query(
        conn,
        "SELECT id_local, CAST(collapsed AS INTEGER) FROM AgLibraryFolderStack",
        |r| {
            Ok(LrStack {
                id: r.get(0)?,
                collapsed: r.get::<_, Option<i64>>(1)?.unwrap_or(0) != 0,
                members: Vec::new(),
            })
        },
    )?
    .into_iter()
    .map(|s| (s.id, s))
    .collect();
    let members = query(
        conn,
        "SELECT stack, image, CAST(position AS REAL), CAST(collapsed AS INTEGER)
         FROM AgLibraryFolderStackImage ORDER BY stack, CAST(position AS REAL), id_local",
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<f64>>(2)?.unwrap_or(f64::MAX),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0,
            ))
        },
    )?;
    for (stack, image, pos, collapsed) in members {
        if let Some(s) = stacks.get_mut(&stack) {
            s.members.push((image, pos));
            s.collapsed |= collapsed;
        }
    }
    lr.stacks = stacks
        .into_values()
        .filter(|s| s.members.len() > 1)
        .collect();
    Ok(())
}
