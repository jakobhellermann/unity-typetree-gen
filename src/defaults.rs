// TODO(ai-review): review for style and correctness
//! Values the parameterless constructor assigns to serialized fields; Unity keeps them for fields missing from the data.
use std::collections::{BTreeMap, HashMap};
use std::io;

use dotnetdll::prelude::Resolution;
use dotnetdll::resolution::{MethodIndex, TypeIndex};
use dotnetdll::resolved::il::Instruction;
use dotnetdll::resolved::members::{FieldSource, MethodSource, UserMethod};
use dotnetdll::resolved::types::TypeDefinition;

use crate::template::TemplateField;

/// Fields by name. A field without an entry starts out zero, null or default-constructed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldDefaults(pub BTreeMap<String, FieldDefault>);

#[derive(Debug, Clone, PartialEq)]
pub enum FieldDefault {
    /// `bool`, `char`, integer and enum constants.
    Int(i64),
    Float(f64),
    String(String),
    /// Assigned something other than a constant, e.g. `new Vector3(1, 1, 1)` or a method result.
    Unknown,
    /// Nested class or struct; for array and list fields: the element.
    Fields(FieldDefaults),
}

/// Constructor assignments by field name; `None` resets the field to its zero value, e.g. `= new List<int>()`.
pub(crate) type Assignments = HashMap<String, Option<FieldDefault>>;

/// Assignments of the parameterless instance `.ctor` of `def`, including the `: this(...)` ctors it chains to.
pub(crate) fn constructor_assignments(
    res: &Resolution,
    def: &TypeDefinition,
) -> Result<Assignments, io::Error> {
    let ty = type_index(res, def)?;
    let parameterless = res
        .enumerate_methods(ty)
        .filter(|(_, method)| method.name == ".ctor")
        .map(|(idx, _)| Ok((idx, res.method_signature(idx).map_err(invalid_data)?)))
        .collect::<Result<Vec<_>, io::Error>>()?
        .into_iter()
        .find(|(_, signature)| signature.parameters.is_empty());

    let mut out = Assignments::new();
    if let Some((ctor, _)) = parameterless {
        assignments_of(res, ty, ctor, &mut out)?;
    }
    Ok(out)
}

fn assignments_of(
    res: &Resolution,
    ty: TypeIndex,
    ctor: MethodIndex,
    out: &mut Assignments,
) -> Result<(), io::Error> {
    let instructions = &res.method_body(ctor).map_err(invalid_data)?.instructions;
    let branches = instructions.iter().any(is_branch);

    for (i, instruction) in instructions.iter().enumerate() {
        match instruction {
            Instruction::Call {
                param0: MethodSource::User(UserMethod::Definition(callee)),
                ..
            } if callee.parent_type() == ty && res[*callee].name == ".ctor" => {
                assignments_of(res, ty, *callee, out)?;
            }
            Instruction::StoreField { param0: field, .. }
            | Instruction::StoreFieldSkipNullCheck(field) => {
                let value = match instructions[..i] {
                    [.., Instruction::LoadArgument(0), ref value] if !branches => {
                        assigned_value(res, value)?
                    }
                    _ => Some(FieldDefault::Unknown),
                };
                out.insert(field_name(res, field).to_string(), value);
            }
            _ => {}
        }
    }
    Ok(())
}

/// A store behind a branch may not run, so its value is not the default.
fn is_branch(instruction: &Instruction) -> bool {
    matches!(
        instruction,
        Instruction::Branch(_)
            | Instruction::BranchEqual(_)
            | Instruction::BranchNotEqual(_)
            | Instruction::BranchGreaterOrEqual(..)
            | Instruction::BranchGreater(..)
            | Instruction::BranchLessOrEqual(..)
            | Instruction::BranchLess(..)
            | Instruction::BranchFalsy(_)
            | Instruction::BranchTruthy(_)
            | Instruction::Switch(_)
            | Instruction::Leave(_)
    )
}

fn assigned_value(
    res: &Resolution,
    instruction: &Instruction,
) -> Result<Option<FieldDefault>, io::Error> {
    Ok(Some(match instruction {
        Instruction::LoadConstantInt32(v) => FieldDefault::Int((*v).into()),
        Instruction::LoadConstantInt64(v) => FieldDefault::Int(*v),
        Instruction::LoadConstantFloat32(v) => FieldDefault::Float((*v).into()),
        Instruction::LoadConstantFloat64(v) => FieldDefault::Float(*v),
        Instruction::LoadString(utf16) => FieldDefault::String(String::from_utf16_lossy(utf16)),
        Instruction::LoadNull => return Ok(None),
        Instruction::NewObject(ctor) if constructor_arity(res, ctor)? == 0 => return Ok(None),
        _ => FieldDefault::Unknown,
    }))
}

fn constructor_arity(res: &Resolution, ctor: &UserMethod) -> Result<usize, io::Error> {
    let parameters = match ctor {
        UserMethod::Definition(idx) => res
            .method_signature(*idx)
            .map_err(invalid_data)?
            .parameters
            .len(),
        UserMethod::Reference(idx) => res
            .method_ref_signature(*idx)
            .map_err(invalid_data)?
            .parameters
            .len(),
    };
    Ok(parameters)
}

fn field_name<'r>(res: &'r Resolution, field: &FieldSource) -> &'r str {
    match field {
        FieldSource::Definition(idx) => &res[*idx].name,
        FieldSource::Reference(idx) => &res[*idx].name,
    }
}

fn type_index(res: &Resolution, def: &TypeDefinition) -> Result<TypeIndex, io::Error> {
    res.type_definitions
        .iter()
        .position(|candidate| std::ptr::eq(candidate, def))
        .and_then(|i| res.type_definition_index(i))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not defined in this assembly", def.type_name()),
            )
        })
}

fn invalid_data(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

pub(crate) fn collect(fields: &[TemplateField]) -> FieldDefaults {
    FieldDefaults(
        fields
            .iter()
            .filter_map(|field| Some((field.name.clone(), field_default(field)?)))
            .collect(),
    )
}

fn field_default(field: &TemplateField) -> Option<FieldDefault> {
    if let Some(default) = &field.default {
        return Some(default.clone());
    }

    if let [array] = field.children.as_slice()
        && array.ty == "Array"
    {
        let data = array.children.iter().find(|c| c.name == "data")?;
        return field_default(data);
    }

    let nested = collect(&field.children);
    (!nested.0.is_empty()).then_some(FieldDefault::Fields(nested))
}
