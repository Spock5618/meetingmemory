use rusqlite::{Row, types::Type};
use serde::{Serialize, de::DeserializeOwned};

use super::error::{DbError, DbResult};

/// Bytes per stored embedding component.
pub const EMBEDDING_COMPONENT_BYTES: usize = std::mem::size_of::<f32>();

/// Encode an L2-normalized embedding as little-endian `f32` bytes.
///
/// Validation here is structural only: values must be finite and the vector
/// must not be empty. Normalization happens in the computation layer.
pub fn encode_embedding(values: &[f32]) -> DbResult<Vec<u8>> {
    if values.is_empty() {
        return Err(DbError::invalid("embedding must not be empty"));
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err(DbError::invalid(
            "embedding contains NaN or infinite values",
        ));
    }
    let mut bytes = Vec::with_capacity(values.len() * EMBEDDING_COMPONENT_BYTES);
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Ok(bytes)
}

/// Decode an embedding BLOB and verify that it matches `dim`.
pub fn decode_embedding(blob: &[u8], dim: i64) -> DbResult<Vec<f32>> {
    if !(1..=4096).contains(&dim) {
        return Err(DbError::invalid(format!(
            "embedding dimension out of range: {dim}"
        )));
    }
    let dim_usize = usize::try_from(dim)
        .map_err(|_| DbError::invalid("embedding dimension does not fit usize"))?;
    let expected = dim_usize
        .checked_mul(EMBEDDING_COMPONENT_BYTES)
        .ok_or_else(|| DbError::invalid("embedding byte length overflow"))?;
    if blob.len() != expected {
        return Err(DbError::invalid(format!(
            "embedding BLOB has {} bytes, expected {expected} for dim {dim}",
            blob.len()
        )));
    }
    let mut values = Vec::with_capacity(dim_usize);
    let (chunks, remainder) = blob.as_chunks::<EMBEDDING_COMPONENT_BYTES>();
    if !remainder.is_empty() {
        return Err(DbError::invalid("embedding BLOB is not a multiple of f32"));
    }
    for chunk in chunks {
        let value = f32::from_le_bytes(*chunk);
        if !value.is_finite() {
            return Err(DbError::invalid(
                "embedding contains NaN or infinite values",
            ));
        }
        values.push(value);
    }
    Ok(values)
}

/// Serialize a typed value for a JSON text column.
pub fn encode_json<T: Serialize + ?Sized>(value: &T) -> DbResult<String> {
    Ok(serde_json::to_string(value)?)
}

/// Deserialize a JSON text column into a typed value.
pub fn decode_json<T: DeserializeOwned>(json: &str) -> DbResult<T> {
    Ok(serde_json::from_str(json)?)
}

/// Read and decode a typed JSON column while mapping inside a row mapper.
pub fn row_json<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}

/// Read and parse a string-backed enum column.
pub fn row_enum<T>(row: &Row<'_>, index: usize) -> rusqlite::Result<T>
where
    T: for<'a> TryFrom<&'a str, Error = DbError>,
{
    let text: String = row.get(index)?;
    T::try_from(text.as_str()).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}

/// Read and parse an optional string-backed enum column.
pub fn row_optional_enum<T>(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<T>>
where
    T: for<'a> TryFrom<&'a str, Error = DbError>,
{
    let text: Option<String> = row.get(index)?;
    match text {
        Some(value) => T::try_from(value.as_str()).map(Some).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
        }),
        None => Ok(None),
    }
}

/// Read and decode an embedding BLOB using the dimension from another column.
pub fn row_embedding(row: &Row<'_>, blob_index: usize, dim: i64) -> rusqlite::Result<Vec<f32>> {
    let blob: Vec<u8> = row.get(blob_index)?;
    decode_embedding(&blob, dim).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(blob_index, Type::Blob, Box::new(error))
    })
}

/// Validate the meeting ID pattern shared by the JSON Schemas and SQLite.
pub fn validate_meeting_id(id: &str) -> DbResult<()> {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return Err(DbError::invalid("meeting id must not be empty"));
    };
    if !first.is_ascii_alphanumeric() {
        return Err(DbError::invalid(
            "meeting id must start with an ASCII letter or digit",
        ));
    }
    if !(2..=64).contains(&id.len())
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        return Err(DbError::invalid(
            "meeting id must be 2-64 characters of [A-Za-z0-9._-]",
        ));
    }
    Ok(())
}

/// Validate the canonical local speaker label pattern.
pub fn validate_local_label(label: &str) -> DbResult<()> {
    if !(1..=32).contains(&label.len())
        || !label
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | ':' | '-'))
    {
        return Err(DbError::invalid(
            "local label must be 1-32 characters of [A-Za-z0-9_.:-]",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedding_round_trip_is_little_endian() {
        let values = vec![-1.0_f32, 0.0, 0.5, 1.0];
        let blob = encode_embedding(&values).expect("encode");
        assert_eq!(blob.len(), values.len() * 4);
        assert_eq!(&blob[..4], &(-1.0_f32).to_le_bytes());
        let decoded = decode_embedding(&blob, 4).expect("decode");
        assert_eq!(decoded, values);
    }

    #[test]
    fn embedding_requires_matching_dim() {
        let blob = encode_embedding(&[0.1, 0.2]).expect("encode");
        assert!(decode_embedding(&blob, 3).is_err());
        assert!(decode_embedding(&blob, 0).is_err());
        assert!(decode_embedding(&[], 1).is_err());
    }

    #[test]
    fn embedding_rejects_non_finite_values() {
        assert!(encode_embedding(&[f32::NAN]).is_err());
        assert!(encode_embedding(&[f32::INFINITY]).is_err());

        let mut blob = encode_embedding(&[0.5]).expect("encode");
        blob.copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode_embedding(&blob, 1).is_err());
    }

    #[test]
    fn json_helpers_round_trip() {
        let encoded = encode_json(&vec!["Person A", "Person B"]).expect("encode");
        let decoded: Vec<String> = decode_json(&encoded).expect("decode");
        assert_eq!(decoded, vec!["Person A", "Person B"]);
        assert!(decode_json::<Vec<String>>("not json").is_err());
    }

    #[test]
    fn ids_and_labels_are_validated() {
        assert!(validate_meeting_id("meeting_01").is_ok());
        assert!(validate_meeting_id("M-1.a_b").is_ok());
        assert!(validate_meeting_id("").is_err());
        assert!(validate_meeting_id("_leading").is_err());
        assert!(validate_meeting_id("bad id").is_err());

        assert!(validate_local_label("SPK_00").is_ok());
        assert!(validate_local_label("bad label").is_err());
        assert!(validate_local_label("").is_err());
    }
}
