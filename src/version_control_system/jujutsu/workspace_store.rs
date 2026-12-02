//! Read and write the store where Jujutsu records the location of the
//! workspaces of a repository, `.jj/repo/workspace_store`.
//!
//! Jujutsu has no command to tell a workspace moved. The store index is a
//! protocol buffer message, a list of workspaces with their name and their
//! path relative to the repository directory `.jj/repo`. Only this format is
//! supported: any other store type or field is refused, rather than lost when
//! writing the index again.
use std::error::Error;
use std::fs::read;
use std::fs::read_to_string;
use std::fs::rename;
use std::fs::write;
use std::path::Path;
use std::path::PathBuf;

/// Store type this module supports.
const STORE_TYPE: &str = "simple_workspace_store";

/// Protocol buffer tag of a length-delimited field 1.
const FIELD_1: u8 = 0x0a;

/// Protocol buffer tag of a length-delimited field 2.
const FIELD_2: u8 = 0x12;

/// A workspace recorded in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreEntry {
    /// Name of the workspace.
    pub name: String,
    /// Path of the workspace, relative to the repository directory
    /// (`.jj/repo`).
    pub path: PathBuf,
}

/// Error for a store this module cannot read.
fn unsupported(store_dir: &Path, reason: &str) -> Box<dyn Error> {
    format!(
        "Unsupported Jujutsu workspace store {}: {reason}",
        store_dir.display()
    )
    .into()
}

/// Read a protocol buffer varint at `pos`, moving `pos` after it.
fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<usize> {
    let mut value: usize = 0;

    for shift in (0..usize::BITS).step_by(7) {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        value |= usize::from(byte & 0x7f).checked_shl(shift)?;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }

    None
}

/// Read the length-delimited fields of a message, as `(tag, content)`.
/// `None` when the message is not made of length-delimited fields only.
fn read_fields(bytes: &[u8]) -> Option<Vec<(u8, &[u8])>> {
    let mut fields = Vec::new();
    let mut pos = 0;

    while pos < bytes.len() {
        let tag = bytes[pos];
        pos += 1;
        // Wire type 2: length-delimited.
        if tag & 0x07 != 2 {
            return None;
        }
        let len = read_varint(bytes, &mut pos)?;
        let end = pos.checked_add(len)?;
        fields.push((tag, bytes.get(pos..end)?));
        pos = end;
    }

    Some(fields)
}

/// Write a length-delimited field.
fn write_field(out: &mut Vec<u8>, tag: u8, content: &[u8]) {
    out.push(tag);
    let mut len = content.len();
    while len >= 0x80 {
        // Truncation intended: the low 7 bits of the length.
        #[allow(clippy::cast_possible_truncation)]
        out.push((len & 0x7f) as u8 | 0x80);
        len >>= 7;
    }
    #[allow(clippy::cast_possible_truncation)]
    out.push(len as u8);
    out.extend_from_slice(content);
}

/// Decode the index of the store. `None` when the format is not the one
/// supported.
fn decode(bytes: &[u8]) -> Option<Vec<StoreEntry>> {
    read_fields(bytes)?
        .into_iter()
        .map(|(tag, workspace)| {
            if tag != FIELD_1 {
                return None;
            }
            let mut name = None;
            let mut path = None;
            for (tag, value) in read_fields(workspace)? {
                let value = String::from_utf8(value.to_vec()).ok()?;
                match tag {
                    FIELD_1 => name = Some(value),
                    FIELD_2 => path = Some(PathBuf::from(value)),
                    _ => return None,
                }
            }
            Some(StoreEntry {
                name: name?,
                path: path?,
            })
        })
        .collect()
}

/// Encode the index of the store.
fn encode(entries: &[StoreEntry]) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut out = Vec::new();

    for entry in entries {
        let path = entry.path.to_str().ok_or_else(|| {
            format!(
                "The path {} of the workspace {} is not valid UTF-8",
                entry.path.display(),
                entry.name
            )
        })?;
        let mut workspace = Vec::new();
        write_field(&mut workspace, FIELD_1, entry.name.as_bytes());
        write_field(&mut workspace, FIELD_2, path.as_bytes());
        write_field(&mut out, FIELD_1, &workspace);
    }

    Ok(out)
}

/// Read the workspaces recorded in the store. A repository without store
/// has none.
pub fn read_store(store_dir: &Path) -> Result<Vec<StoreEntry>, Box<dyn Error>> {
    let index = store_dir.join("index");

    if !index.is_file() {
        return Ok(Vec::new());
    }

    let store_type = read_to_string(store_dir.join("type"))?;
    if store_type.trim_end() != STORE_TYPE {
        return Err(unsupported(
            store_dir,
            &format!("type {store_type:?} instead of {STORE_TYPE:?}"),
        ));
    }

    decode(&read(&index)?)
        .ok_or_else(|| unsupported(store_dir, "unexpected index content"))
}

/// Write the workspaces in the store, replacing the index atomically.
pub fn write_store(
    store_dir: &Path,
    entries: &[StoreEntry],
) -> Result<(), Box<dyn Error>> {
    let index = store_dir.join("index");
    let tmp = store_dir.join("index.rt-tmp");

    write(&tmp, encode(entries)?)?;
    rename(&tmp, &index)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Index Jujutsu wrote for a default workspace and an `agent` one.
    const INDEX: &[u8] = b"\x0a\x10\x0a\x07default\x12\x05../..\
                           \x0a\x1c\x0a\x05agent\x12\x13../../../agent/repo";

    /// Entries of `INDEX`.
    fn entries() -> Vec<StoreEntry> {
        vec![
            StoreEntry {
                name: "default".to_string(),
                path: PathBuf::from("../.."),
            },
            StoreEntry {
                name: "agent".to_string(),
                path: PathBuf::from("../../../agent/repo"),
            },
        ]
    }

    #[test]
    fn decode_index() {
        assert_eq!(decode(INDEX), Some(entries()));
    }

    #[test]
    fn encode_index() {
        assert_eq!(encode(&entries()).expect("UTF-8 paths"), INDEX);
    }

    #[test]
    fn long_paths_round_trip() {
        let entries = vec![StoreEntry {
            name: "long".to_string(),
            path: PathBuf::from("../".repeat(100)),
        }];

        assert_eq!(
            decode(&encode(&entries).expect("UTF-8 paths")),
            Some(entries)
        );
    }

    #[test]
    fn unknown_fields_are_refused() {
        // Field 3 in a workspace.
        assert_eq!(decode(b"\x0a\x05\x0a\x01a\x1a\x00"), None);
        // Field 2 at the top level.
        assert_eq!(decode(b"\x12\x00"), None);
        // Varint field.
        assert_eq!(decode(b"\x08\x01"), None);
        // Truncated field.
        assert_eq!(decode(b"\x0a\x05\x0a\x01a"), None);
    }

    #[test]
    fn unknown_store_type_is_refused() {
        let dir = tempfile::tempdir().expect("cannot create directory");
        write(dir.path().join("type"), "other_store").expect("cannot write");
        write(dir.path().join("index"), INDEX).expect("cannot write");

        assert!(read_store(dir.path()).is_err());
    }

    #[test]
    fn store_round_trips() {
        let dir = tempfile::tempdir().expect("cannot create directory");
        write(dir.path().join("type"), STORE_TYPE).expect("cannot write");
        write_store(dir.path(), &entries()).expect("cannot write the store");

        assert_eq!(read_store(dir.path()).expect("valid store"), entries());
    }

    #[test]
    fn missing_store_is_empty() {
        let dir = tempfile::tempdir().expect("cannot create directory");

        assert_eq!(read_store(dir.path()).expect("no store"), []);
    }
}
