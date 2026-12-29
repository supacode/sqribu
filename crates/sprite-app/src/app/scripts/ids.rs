//! Unique IDs and version numbers for scripts.

use std::cmp::Ordering;

use mlua::{Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use super::geometry::{text, whole};

/// The version of what scripts can use, as those ask for it that need something
/// newer. It is not that of the app.
pub(super) const VERSION: &str = "1.3.17";
/// The same as a number that goes up with each change.
pub(super) const API_VERSION: i32 = 42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Uuid(pub(super) sprite_core::Uuid);

impl Uuid {
    /// From 32 hex digits with dashes in between.
    fn parse(text: &str) -> Option<Self> {
        let digits: Vec<u8> = text.bytes().filter(|byte| *byte != b'-').collect();
        if digits.len() != 32 || !digits.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let number = u128::from_str_radix(str::from_utf8(&digits).ok()?, 16).ok()?;
        Some(Self(sprite_core::Uuid(number.to_be_bytes())))
    }

    /// A copy, one from a text, or else a new one. What makes no sense is all zeros.
    pub(super) fn of(value: &Value) -> Self {
        if let Some(id) = value.as_userdata().and_then(|data| data.borrow::<Self>().ok().map(|id| *id)) {
            return id;
        }
        match text(value) {
            Some(text) => Self::parse(&text).unwrap_or(Self(sprite_core::Uuid([0; 16]))),
            None => Self(sprite_core::Uuid::random()),
        }
    }
}

impl UserData for Uuid {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Uuid");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |_, this, place: Value| {
            let place = whole(&place).and_then(|place| usize::try_from(place).ok()?.checked_sub(1));
            Ok(place.and_then(|place| this.0.0.get(place).copied()))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(super::parts::is_same(this, &other)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.0.to_string()));
    }
}

/// Such as 1.3.2-beta4.
#[derive(Clone, Debug, Default)]
pub(super) struct Version {
    numbers: Vec<u32>,
    /// What comes after the dash. It is empty for finished versions.
    label: String,
    label_number: u32,
}

/// The number at the start of a text, or 0.
fn leading_number(text: &str) -> u32 {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    text[..end].parse().unwrap_or(0)
}

impl Version {
    pub(super) fn parse(text: &str) -> Self {
        if text.is_empty() {
            return Self::default();
        }
        let (numbers, rest) = text.split_once('-').unwrap_or((text, ""));
        let end = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
        Self {
            numbers: numbers.split('.').map(leading_number).collect(),
            label: rest[..end].to_owned(),
            label_number: leading_number(&rest[end..]),
        }
    }

    fn number(&self, place: usize) -> u32 {
        self.numbers.get(place).copied().unwrap_or(0)
    }

    pub(super) fn compare(&self, other: &Self) -> Ordering {
        let numbers = (0..self.numbers.len().max(other.numbers.len())).map(|place| self.number(place).cmp(&other.number(place)));
        numbers.fold(Ordering::Equal, Ordering::then).then_with(|| {
            // What has a label comes before the finished one.
            let finished = self.label.is_empty().cmp(&other.label.is_empty());
            finished.then_with(|| self.label.cmp(&other.label)).then(self.label_number.cmp(&other.label_number))
        })
    }
}

impl UserData for Version {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Version");
        for (place, name) in ["major", "minor", "patch"].into_iter().enumerate() {
            fields.add_field_method_get(name, move |_, this| Ok(this.number(place)));
        }
        fields.add_field_method_get("prereleaseLabel", |_, this| Ok(this.label.clone()));
        fields.add_field_method_get("prereleaseNumber", |_, this| Ok(this.label_number));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        let compared = |this: &Self, other: &Value| {
            let other = other.as_userdata().and_then(|data| data.borrow::<Self>().ok().map(|other| this.compare(&other)));
            other.ok_or_else(|| mlua::Error::runtime("A version can only be compared with another one."))
        };
        methods.add_meta_method(MetaMethod::Eq, move |_, this, other: Value| {
            Ok(compared(this, &other).is_ok_and(Ordering::is_eq))
        });
        methods.add_meta_function(MetaMethod::Lt, move |_, (this, other): (mlua::UserDataRef<Self>, Value)| {
            compared(&this, &other).map(Ordering::is_lt)
        });
        methods.add_meta_function(MetaMethod::Le, move |_, (this, other): (mlua::UserDataRef<Self>, Value)| {
            compared(&this, &other).map(Ordering::is_le)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            let numbers: Vec<_> = this.numbers.iter().map(u32::to_string).collect();
            let label_number = Some(this.label_number).filter(|number| *number > 0).map(|number| number.to_string());
            let dash = if this.label.is_empty() && label_number.is_none() { "" } else { "-" };
            Ok(format!("{}{dash}{}{}", numbers.join("."), this.label, label_number.unwrap_or_default()))
        });
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();
    globals.set("Uuid", lua.create_function(|_, value: Value| Ok(Uuid::of(&value)))?)?;
    globals.set("Version", lua.create_function(|_, value: Value| {
        let copy = value.as_userdata().and_then(|data| data.borrow::<Version>().ok().map(|version| version.clone()));
        Ok(copy.unwrap_or_else(|| Version::parse(&text(&value).unwrap_or_default())))
    })?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::ran;

    #[test]
    fn ids_are_unique_and_can_be_written_down() {
        let script = "local a, b = Uuid(), Uuid()
            print(a == Uuid(a), a == b, Uuid(tostring(a)) == a, #tostring(a), a[0], a[17], a[-1], a.x)
            local c = Uuid('01020304-0506-0708-090a-0b0c0d0e0f10')
            print(c[1], c[16], c, Uuid('no'))";
        let expected = "true\tfalse\ttrue\t36\tnil\tnil\tnil\tnil\n1\t16\t01020304-0506-0708-090a-0b0c0d0e0f10\t00000000-0000-0000-0000-000000000000";
        assert_eq!(ran(script).1, expected);
    }

    #[test]
    fn versions_are_in_order() {
        let script = "local v = Version('1.2.10-beta4')
            print(v.major, v.minor, v.patch, v.prereleaseLabel, v.prereleaseNumber, v, Version('2'))
            print(Version('1') == Version('1.0'), Version('1.0.1') > Version('1'), Version('1.9') < Version('1.10'))
            print(Version('1-a2') < Version('1-a10'), Version('1-b') > Version('1-a'), Version('1') > Version('1-b'), Version('1') <= Version('1'))
            print(Version().major, Version('x.99999999999').minor, pcall(function() return v < 3 end))
            print(app.version >= Version('1.3'), app.apiVersion)";
        let text = ran(script).1;
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines[..3], ["1\t2\t10\tbeta\t4\t1.2.10-beta4\t2", "true\ttrue\ttrue", "true\ttrue\ttrue\ttrue"]);
        assert!(lines[3].starts_with("0\t0\tfalse\t"), "{text}");
        assert_eq!(lines[4], "true\t42");
    }
}
