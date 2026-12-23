use crate::{CoreError, MAX_FRAME_BYTES};
use core_domain::{ErrorCode, RequestId};
use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeSeed, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor},
};
use serde_json::Value;
use std::{borrow::Cow, collections::HashSet, fmt};

pub(crate) fn invalid(message: &'static str) -> CoreError {
    CoreError::new(ErrorCode::InvalidConfiguration, message)
}

pub(crate) fn frame_text(bytes: &[u8]) -> Result<&str, CoreError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(invalid("Frame exceeds size limit."));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("Frame is not UTF-8."))?;
    let text = text.strip_suffix('\n').map_or(text, |body| body);
    if text.contains('\n') || text.as_bytes().last().is_some_and(u8::is_ascii_whitespace) {
        return Err(invalid(
            "Frame contains embedded line breaks or trailing whitespace.",
        ));
    }
    Ok(text)
}

struct Key<'de>(Cow<'de, str>);
impl<'de> DeserializeSeed<'de> for KeySeed {
    type Value = Cow<'de, str>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_str(self).map(|k| k.0)
    }
}
struct KeySeed;
impl<'de> Visitor<'de> for KeySeed {
    type Value = Key<'de>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON object key")
    }
    fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
        Ok(Key(Cow::Borrowed(v)))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(Key(Cow::Owned(v.to_owned())))
    }
    fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
        Ok(Key(Cow::Owned(v)))
    }
}

struct Scan;
impl<'de> DeserializeSeed<'de> for Scan {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Scan {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON with unique object keys")
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        while a.next_element_seed(Scan)?.is_some() {}
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        let mut seen: HashSet<Cow<'de, str>> = match a.size_hint() {
            Some(n) => HashSet::with_capacity(n),
            None => HashSet::new(),
        };
        while let Some(key) = a.next_key_seed(KeySeed)? {
            if !seen.insert(key) {
                return Err(de::Error::custom("duplicate object key"));
            }
            a.next_value_seed(Scan)?;
        }
        Ok(())
    }
}

pub(crate) fn parse<T: de::DeserializeOwned>(text: &str) -> Result<T, CoreError> {
    let error = |_| invalid("Invalid JSON frame or duplicate object key.");
    let mut d = serde_json::Deserializer::from_str(text);
    Scan.deserialize(&mut d).map_err(error)?;
    d.end().map_err(error)?;
    let mut d = serde_json::Deserializer::from_str(text);
    T::deserialize(Objects(&mut d)).map_err(|_| invalid("Invalid request envelope."))
}

#[derive(Deserialize)]
struct Correlation {
    request_id: RequestId,
}

pub fn extract_request_id(bytes: &[u8]) -> Option<RequestId> {
    if bytes.len() > MAX_FRAME_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut d = serde_json::Deserializer::from_str(text);
    let correlation = Correlation::deserialize(Objects(&mut d)).ok()?;
    d.end().ok()?;
    Some(correlation.request_id)
}

pub(crate) fn from_value<T: de::DeserializeOwned>(value: Value) -> Result<T, serde_json::Error> {
    T::deserialize(Objects(value))
}

struct Objects<T>(T);

macro_rules! forward {
    ($($name:ident $(($($arg:ident: $ty:ty),+))?),+ $(,)?) => {$(
        fn $name<V: Visitor<'de>>(self, $($($arg: $ty,)+)? visitor: V) -> Result<V::Value, Self::Error> {
            self.0.$name($($($arg,)+)? Objects(visitor))
        }
    )+};
}

impl<'de, D: Deserializer<'de>> Deserializer<'de> for Objects<D> {
    type Error = D::Error;
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        v: V,
    ) -> Result<V::Value, Self::Error> {
        self.0.deserialize_map(Objects(v))
    }
    forward! {
        deserialize_any, deserialize_bool, deserialize_i8, deserialize_i16, deserialize_i32, deserialize_i64, deserialize_i128,
        deserialize_u8, deserialize_u16, deserialize_u32, deserialize_u64, deserialize_u128, deserialize_f32, deserialize_f64,
        deserialize_char, deserialize_str, deserialize_string, deserialize_bytes, deserialize_byte_buf, deserialize_option,
        deserialize_unit, deserialize_unit_struct(name: &'static str), deserialize_newtype_struct(name: &'static str),
        deserialize_seq, deserialize_tuple(len: usize), deserialize_tuple_struct(name: &'static str, len: usize),
        deserialize_map, deserialize_enum(name: &'static str, variants: &'static [&'static str]), deserialize_identifier, deserialize_ignored_any,
    }
}

impl<'de, S: DeserializeSeed<'de>> DeserializeSeed<'de> for Objects<S> {
    type Value = S::Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        self.0.deserialize(Objects(d))
    }
}

macro_rules! forward_visit {
    ($($name:ident($t:ty)),+ $(,)?) => {$(
        fn $name<E: de::Error>(self, value: $t) -> Result<Self::Value, E> { self.0.$name(value) }
    )+};
}

impl<'de, V: Visitor<'de>> Visitor<'de> for Objects<V> {
    type Value = V::Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.expecting(f)
    }
    forward_visit! {
        visit_bool(bool), visit_i8(i8), visit_i16(i16), visit_i32(i32), visit_i64(i64), visit_i128(i128),
        visit_u8(u8), visit_u16(u16), visit_u32(u32), visit_u64(u64), visit_u128(u128), visit_f32(f32), visit_f64(f64),
        visit_char(char), visit_str(&str), visit_borrowed_str(&'de str), visit_string(String),
        visit_bytes(&[u8]), visit_borrowed_bytes(&'de [u8]), visit_byte_buf(Vec<u8>),
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        self.0.visit_unit()
    }
    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        self.0.visit_none()
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        self.0.visit_some(Objects(d))
    }
    fn visit_newtype_struct<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        self.0.visit_newtype_struct(Objects(d))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
        self.0.visit_seq(Objects(a))
    }
    fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
        self.0.visit_map(Objects(a))
    }
    fn visit_enum<A: EnumAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
        self.0.visit_enum(Objects(a))
    }
}

impl<'de, A: SeqAccess<'de>> SeqAccess<'de> for Objects<A> {
    type Error = A::Error;
    fn next_element_seed<S: DeserializeSeed<'de>>(
        &mut self,
        s: S,
    ) -> Result<Option<S::Value>, Self::Error> {
        self.0.next_element_seed(Objects(s))
    }
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for Objects<A> {
    type Error = A::Error;
    fn next_key_seed<S: DeserializeSeed<'de>>(
        &mut self,
        s: S,
    ) -> Result<Option<S::Value>, Self::Error> {
        self.0.next_key_seed(s)
    }
    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, s: S) -> Result<S::Value, Self::Error> {
        self.0.next_value_seed(Objects(s))
    }
}

impl<'de, A: EnumAccess<'de>> EnumAccess<'de> for Objects<A> {
    type Error = A::Error;
    type Variant = Objects<A::Variant>;
    fn variant_seed<S: DeserializeSeed<'de>>(
        self,
        s: S,
    ) -> Result<(S::Value, Self::Variant), Self::Error> {
        self.0
            .variant_seed(s)
            .map(|(key, value)| (key, Objects(value)))
    }
}

impl<'de, A: VariantAccess<'de>> VariantAccess<'de> for Objects<A> {
    type Error = A::Error;
    fn unit_variant(self) -> Result<(), Self::Error> {
        self.0.unit_variant()
    }
    fn newtype_variant_seed<S: DeserializeSeed<'de>>(self, s: S) -> Result<S::Value, Self::Error> {
        self.0.newtype_variant_seed(Objects(s))
    }
    fn tuple_variant<V: Visitor<'de>>(self, len: usize, v: V) -> Result<V::Value, Self::Error> {
        self.0.tuple_variant(len, Objects(v))
    }
    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        v: V,
    ) -> Result<V::Value, Self::Error> {
        self.0.struct_variant(fields, Objects(v))
    }
}
