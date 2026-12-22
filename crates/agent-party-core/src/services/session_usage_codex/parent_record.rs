use serde::Deserialize;

#[derive(Default)]
pub(super) struct ParentRecord {
    pub(super) timestamp: Option<serde_json::Value>,
    pub(super) event_type: Option<serde_json::Value>,
    pub(super) payload: Option<ParentPayload>,
}

#[derive(Default)]
pub(super) struct ParentPayload {
    pub(super) event_type: Option<serde_json::Value>,
    pub(super) info: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
pub(super) enum ParentField {
    Timestamp,
    #[serde(rename = "type")]
    EventType,
    Payload,
    Info,
    #[serde(other)]
    Other,
}

// Deserialize ignored values normally so invalid Unicode escapes, numeric
// overflow, and excessive nesting retain Value's validation without its allocations.
pub(super) struct IgnoredJsonValue;

impl<'de> Deserialize<'de> for IgnoredJsonValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ObjectOrIgnored(Self))
    }
}

// Preserve Value::get's permissive handling of non-object records/payloads.
// Validate and discard them in one pass instead of rebuilding a full Value.
pub(super) struct ObjectOrIgnored<T>(T);

impl<'de, T: serde::de::Visitor<'de, Value = T>> serde::de::Visitor<'de> for ObjectOrIgnored<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<T, E> {
        Ok(self.0)
    }

    fn visit_bool<E>(self, _: bool) -> Result<T, E> {
        Ok(self.0)
    }

    fn visit_i64<E>(self, _: i64) -> Result<T, E> {
        Ok(self.0)
    }

    fn visit_u64<E>(self, _: u64) -> Result<T, E> {
        Ok(self.0)
    }

    fn visit_f64<E>(self, _: f64) -> Result<T, E> {
        Ok(self.0)
    }

    fn visit_str<E>(self, _: &str) -> Result<T, E> {
        Ok(self.0)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut sequence: A) -> Result<T, A::Error> {
        while sequence.next_element::<IgnoredJsonValue>()?.is_some() {}
        Ok(self.0)
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        self.0.visit_map(map)
    }
}

impl<'de> serde::de::Visitor<'de> for IgnoredJsonValue {
    type Value = Self;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_key::<Self>()?.is_some() {
            map.next_value::<Self>()?;
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for ParentRecord {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ObjectOrIgnored(Self::default()))
    }
}

impl<'de> serde::de::Visitor<'de> for ParentRecord {
    type Value = Self;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a rollout record")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(mut self, mut map: A) -> Result<Self, A::Error> {
        while let Some(field) = map.next_key::<ParentField>()? {
            match field {
                ParentField::Timestamp => self.timestamp = map.next_value()?,
                ParentField::EventType => self.event_type = map.next_value()?,
                ParentField::Payload => self.payload = map.next_value()?,
                _ => {
                    map.next_value::<IgnoredJsonValue>()?;
                }
            }
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for ParentPayload {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ObjectOrIgnored(Self::default()))
    }
}

impl<'de> serde::de::Visitor<'de> for ParentPayload {
    type Value = Self;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a rollout payload")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(mut self, mut map: A) -> Result<Self, A::Error> {
        while let Some(field) = map.next_key::<ParentField>()? {
            match field {
                ParentField::EventType => self.event_type = map.next_value()?,
                ParentField::Info => self.info = map.next_value()?,
                _ => {
                    map.next_value::<IgnoredJsonValue>()?;
                }
            }
        }
        Ok(self)
    }
}

pub(super) fn parse_parent_record(line: &str) -> Result<ParentRecord, serde_json::Error> {
    serde_json::from_str(line)
}
