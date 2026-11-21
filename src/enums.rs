// TODO(ai-review): review for style and correctness
//! Enum types of serialized fields.
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::template::TemplateField;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDef {
    /// Defining assembly, e.g. `Assembly-CSharp.dll`.
    pub assembly: String,
    pub namespace: String,
    /// Nested types as `Outer/Inner`.
    pub name: String,
    pub flags: bool,
    /// `(value, name)` in declaration order. Values can repeat.
    pub variants: Vec<(i64, String)>,
}

/// Enum fields by name. Fields without an enum below them are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldEnums(pub BTreeMap<String, EnumField>);

/// For array and list fields: the element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnumField {
    Enum(Arc<EnumDef>),
    Fields(FieldEnums),
}

pub(crate) fn collect(fields: &[TemplateField]) -> FieldEnums {
    FieldEnums(
        fields
            .iter()
            .filter_map(|field| Some((field.name.clone(), enum_field(field)?)))
            .collect(),
    )
}

fn enum_field(field: &TemplateField) -> Option<EnumField> {
    if let Some(def) = &field.enum_def {
        return Some(EnumField::Enum(Arc::clone(def)));
    }

    if let [array] = field.children.as_slice()
        && array.ty == "Array"
    {
        let data = array.children.iter().find(|c| c.name == "data")?;
        return enum_field(data);
    }

    let nested = collect(&field.children);
    (!nested.0.is_empty()).then_some(EnumField::Fields(nested))
}
