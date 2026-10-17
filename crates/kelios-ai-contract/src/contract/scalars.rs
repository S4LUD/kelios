use super::*;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Ticks(pub String);
impl Ticks {
    pub fn value(&self) -> Result<u64, String> {
        let value = self
            .0
            .parse::<u64>()
            .map_err(|_| "invalid decimal tick value")?;
        if value.to_string() != self.0 {
            return Err("ticks must be a canonical unsigned decimal string".into());
        }
        Ok(value)
    }
}
impl JsonSchema for Ticks {
    fn schema_name() -> Cow<'static, str> {
        "Ticks".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type":"string","pattern":"^(0|[1-9][0-9]{0,19})$","maxLength":20})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Entity(pub String);
impl JsonSchema for Entity {
    fn schema_name() -> Cow<'static, str> {
        "Entity".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type":"string","minLength":1,"maxLength":128})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Effect(pub VideoAdjustmentProperty);
impl JsonSchema for Effect {
    fn schema_name() -> Cow<'static, str> {
        "Effect".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let names: Vec<_> = VideoAdjustmentProperty::ALL
            .iter()
            .map(|(p, _)| serde_json::to_value(p).unwrap())
            .collect();
        json_schema!({"type":"string","enum":names})
    }
}
