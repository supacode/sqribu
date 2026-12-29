//! User data chunks: colors, texts and properties.

use super::{AsepriteError, Reader, Result, USER_DATA, chunk, put_string, put16, put32};
use crate::{
    Color, UserData, Uuid, Value,
    user_data::{Decimal, Precision, Properties, set_property},
};

/// How many lists and maps can be inside of each other. That is Aseprite's limit.
const MAX_DEPTH: usize = 128;

/// What the numbers for the types of values mean.
mod kind {
    /// In a list: every value has its own type.
    pub const MIXED: u16 = 0;
    pub const BOOL: u16 = 1;
    pub const INT8: u16 = 2;
    pub const UINT8: u16 = 3;
    pub const INT16: u16 = 4;
    pub const UINT16: u16 = 5;
    pub const INT32: u16 = 6;
    pub const UINT32: u16 = 7;
    pub const INT64: u16 = 8;
    pub const UINT64: u16 = 9;
    pub const FIXED: u16 = 10;
    pub const FLOAT: u16 = 11;
    pub const DOUBLE: u16 = 12;
    pub const STRING: u16 = 13;
    pub const POINT: u16 = 14;
    pub const SIZE: u16 = 15;
    pub const RECT: u16 = 16;
    pub const LIST: u16 = 17;
    pub const MAP: u16 = 18;
    pub const UUID: u16 = 19;
}

/// What a chunk holds, and whether something in it had to be left out.
pub(super) fn read(data: &mut Reader<'_>) -> Result<(UserData, bool)> {
    let flags = data.u32()?;
    let mut lost = flags & !7 != 0;
    let text = if flags & 1 != 0 { data.string()? } else { String::new() };
    let color: Option<Color> = if flags & 2 != 0 { Some(data.array()?) } else { None };
    let mut properties = Properties::new();
    if flags & 4 != 0 {
        let size = data.u32()? as usize;
        let mut maps = Reader(data.bytes(size.checked_sub(4).ok_or(AsepriteError::Damaged)?)?);
        for _ in 0..maps.u32()? {
            // Others belong to extensions.
            let own = maps.u32()? == 0;
            match read_map(&mut maps, 0) {
                Ok(map) if own => properties = map,
                Ok(map) => lost |= !map.is_empty(),
                // The rest of the file is fine even if this is in some newer form.
                Err(_) => {
                    lost = true;
                    break;
                }
            }
        }
    }
    Ok((UserData { color: color.filter(|color| color[3] != 0), text, properties }, lost))
}

fn read_map(data: &mut Reader<'_>, depth: usize) -> Result<Properties> {
    let mut properties = Properties::new();
    let count = data.u32()?;
    // Looking for the same name every time would take too long with very many.
    let mut names = std::collections::HashSet::new();
    for _ in 0..count {
        let name = data.string()?;
        let kind = data.u16()?;
        let value = read_value(data, kind, depth)?;
        if names.insert(name.clone()) {
            properties.push((name, value));
        } else {
            set_property(&mut properties, &name, value);
        }
    }
    Ok(properties)
}

fn read_value(data: &mut Reader<'_>, kind: u16, depth: usize) -> Result<Value> {
    if depth > MAX_DEPTH {
        return Err(AsepriteError::Damaged);
    }
    Ok(match kind {
        kind::BOOL => Value::Bool(data.u8()? != 0),
        kind::INT8 => Value::Whole(i8::from_le_bytes(data.array()?).into()),
        kind::UINT8 => Value::Whole(data.u8()?.into()),
        kind::INT16 => Value::Whole(data.i16()?.into()),
        kind::UINT16 => Value::Whole(data.u16()?.into()),
        kind::INT32 => Value::Whole(data.i32()?.into()),
        kind::UINT32 => Value::Whole(data.u32()?.into()),
        kind::INT64 => Value::Whole(i64::from_le_bytes(data.array()?).into()),
        kind::UINT64 => Value::Whole(u64::from_le_bytes(data.array()?).into()),
        kind::FIXED => Value::Decimal(Decimal::with(f64::from(data.i32()?) / 65536.0, Precision::Fixed)),
        kind::FLOAT => {
            let value = f32::from_le_bytes(data.array()?);
            Value::Decimal(Decimal::with(value.into(), Precision::Single))
        }
        kind::DOUBLE => Value::Decimal(Decimal::new(f64::from_le_bytes(data.array()?))),
        kind::STRING => Value::Text(data.string()?),
        kind::POINT => Value::Point([data.i32()?, data.i32()?]),
        kind::SIZE => Value::Size([data.i32()?, data.i32()?]),
        kind::RECT => Value::Rect([data.i32()?, data.i32()?, data.i32()?, data.i32()?]),
        kind::LIST => {
            let (count, shared) = (data.u32()?, data.u16()?);
            let mut values = Vec::new();
            for _ in 0..count {
                let kind = if shared == kind::MIXED { data.u16()? } else { shared };
                values.push(read_value(data, kind, depth + 1)?);
            }
            Value::List(values)
        }
        kind::MAP => Value::Map(read_map(data, depth + 1)?),
        kind::UUID => Value::Uuid(Uuid(data.array()?)),
        _ => return Err(AsepriteError::Damaged),
    })
}

pub(super) fn write(data: &UserData) -> Vec<u8> {
    let mut body = Vec::new();
    let has_properties = !data.properties.is_empty();
    let flags = u32::from(!data.text.is_empty())
        | u32::from(data.color.is_some()) << 1
        | u32::from(has_properties) << 2;
    put32(&mut body, flags);
    if !data.text.is_empty() {
        put_string(&mut body, &data.text);
    }
    if let Some(color) = data.color {
        body.extend(color);
    }
    if has_properties {
        let mut maps = Vec::new();
        // Just the user's own.
        put32(&mut maps, 1);
        put32(&mut maps, 0);
        write_map(&mut maps, &data.properties);
        put32(&mut body, maps.len() as u32 + 4);
        body.extend(maps);
    }
    chunk(USER_DATA, &body)
}

/// The type to write a value as. Whole numbers get the smallest one that fits, as
/// in Aseprite.
fn kind_of(value: &Value) -> u16 {
    match value {
        Value::Bool(_) => kind::BOOL,
        Value::Whole(value) => match *value {
            -0x80..=0x7F => kind::INT8,
            0x80..=0xFF => kind::UINT8,
            -0x8000..=0x7FFF => kind::INT16,
            0x8000..=0xFFFF => kind::UINT16,
            -0x8000_0000..=0x7FFF_FFFF => kind::INT32,
            0x8000_0000..=0xFFFF_FFFF => kind::UINT32,
            ..=0x7FFF_FFFF_FFFF_FFFF => kind::INT64,
            _ => kind::UINT64,
        },
        Value::Decimal(value) => match value.precision {
            Precision::Fixed => kind::FIXED,
            Precision::Single => kind::FLOAT,
            Precision::Double => kind::DOUBLE,
        },
        Value::Text(_) => kind::STRING,
        Value::Point(_) => kind::POINT,
        Value::Size(_) => kind::SIZE,
        Value::Rect(_) => kind::RECT,
        Value::List(_) => kind::LIST,
        Value::Map(_) => kind::MAP,
        Value::Uuid(_) => kind::UUID,
    }
}

fn write_map(out: &mut Vec<u8>, properties: &Properties) {
    put32(out, properties.len() as u32);
    for (name, value) in properties {
        put_string(out, name);
        put16(out, kind_of(value));
        write_value(out, value);
    }
}

/// Without its type, which has to come before.
fn write_value(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Bool(on) => out.push((*on).into()),
        Value::Whole(whole) => {
            let size = match kind_of(value) {
                kind::INT8 | kind::UINT8 => 1,
                kind::INT16 | kind::UINT16 => 2,
                kind::INT32 | kind::UINT32 => 4,
                _ => 8,
            };
            out.extend(&whole.to_le_bytes()[..size]);
        }
        Value::Decimal(value) => match value.precision {
            Precision::Fixed => out.extend(((value.get() * 65536.0) as i32).to_le_bytes()),
            Precision::Single => out.extend((value.get() as f32).to_le_bytes()),
            Precision::Double => out.extend(value.get().to_le_bytes()),
        },
        Value::Text(text) => put_string(out, text),
        Value::Point(numbers) | Value::Size(numbers) => numbers.iter().for_each(|n| out.extend(n.to_le_bytes())),
        Value::Rect(numbers) => numbers.iter().for_each(|n| out.extend(n.to_le_bytes())),
        Value::List(values) => {
            put32(out, values.len() as u32);
            let first = values.first().map_or(kind::MIXED, kind_of);
            let shared = if values.iter().all(|value| kind_of(value) == first) { first } else { kind::MIXED };
            put16(out, shared);
            for value in values {
                if shared == kind::MIXED {
                    put16(out, kind_of(value));
                }
                write_value(out, value);
            }
        }
        Value::Map(properties) => write_map(out, properties),
        Value::Uuid(id) => out.extend(id.0),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Something of every type.
    pub fn sample() -> UserData {
        let whole = [0, -1, 127, 128, 255, 256, -129, 65535, 65536, -40000, 1 << 31, 1 << 40, i64::MIN.into(), u64::MAX.into()];
        let whole: Vec<Value> = whole.into_iter().map(Value::Whole).collect();
        let decimal = |value, precision| Value::Decimal(Decimal::with(value, precision));
        let properties = [
            ("solid", Value::Bool(true)),
            ("numbers", Value::List(whole)),
            ("fixed", decimal(-1.25, Precision::Fixed)),
            ("single", decimal(f64::from(0.1_f32), Precision::Single)),
            ("double", decimal(0.1, Precision::Double)),
            ("größe", Value::Text("groß\n".into())),
            ("point", Value::Point([-3, 4])),
            ("size", Value::Size([5, 6])),
            ("rect", Value::Rect([1, 2, 3, 4])),
            ("empty", Value::List(Vec::new())),
            ("same", Value::List(vec![Value::Bool(false), Value::Bool(true)])),
            ("map", Value::Map(vec![("deep".into(), Value::List(vec![Value::Map(Vec::new()), Value::Uuid(Uuid([7; 16]))]))])),
        ];
        UserData {
            color: Some([10, 20, 30, 200]),
            text: "A note\nwith two lines".into(),
            properties: properties.map(|(name, value)| (name.to_owned(), value)).into(),
        }
    }

    /// The chunk without its header.
    fn body(data: &UserData) -> Vec<u8> {
        write(data)[6..].to_vec()
    }

    #[test]
    fn every_type_survives() {
        let (read, lost) = read(&mut Reader(&body(&sample()))).unwrap();
        assert_eq!((read, lost), (sample(), false));
    }

    /// Byte by byte as the specification has it.
    #[test]
    fn it_is_written_as_specified() {
        let data = UserData {
            color: Some([1, 2, 3, 4]),
            text: "hi".into(),
            properties: vec![("a".into(), Value::List(vec![Value::Whole(5), Value::Whole(6)]))],
        };
        let expected = [
            &[7, 0, 0, 0][..],
            &[2, 0, b'h', b'i'],
            &[1, 2, 3, 4],
            // Size with itself, one map, the user's, one property.
            &[29, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0],
            &[1, 0, b'a', 17, 0],
            // Two signed bytes.
            &[2, 0, 0, 0, 2, 0, 5, 6],
        ];
        assert_eq!(body(&data), expected.concat());
    }

    #[test]
    fn what_cannot_be_kept_is_noticed() {
        let own = UserData { properties: vec![("a".into(), Value::Bool(true))], ..UserData::default() };
        let mut extension = body(&own);
        // The key of the map.
        extension[12] = 3;
        assert_eq!(read(&mut Reader(&extension)).unwrap(), (UserData::default(), true));
        let mut unknown = body(&own);
        let kind = unknown.len() - 3;
        unknown[kind] = 99;
        assert_eq!(read(&mut Reader(&unknown)).unwrap(), (UserData::default(), true));
        // Lists in lists in lists.
        let mut deep = Value::Bool(true);
        for _ in 0..1000 {
            deep = Value::List(vec![deep]);
        }
        let deep = UserData { properties: vec![("a".into(), deep)], ..UserData::default() };
        assert_eq!(read(&mut Reader(&body(&deep))).unwrap(), (UserData::default(), true));
    }
}
