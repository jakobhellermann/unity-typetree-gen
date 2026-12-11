// TODO(ai-review): review for style and correctness
//! Values the parameterless constructor assigns to serialized fields; Unity keeps them for fields missing from the data.
use std::collections::{BTreeMap, HashMap};
use std::io;

use dotnetdll::prelude::Resolution;
use dotnetdll::resolution::{MethodIndex, TypeIndex};
use dotnetdll::resolved::il::Instruction;
use dotnetdll::resolved::members::{FieldSource, MethodReferenceParent, MethodSource, UserMethod};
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
    /// Assigned something the constructor evaluation doesn't model, e.g. a method result.
    Unknown,
    /// Nested class or struct; for array and list fields: the element.
    Fields(FieldDefaults),
    /// An array with exactly these elements, e.g. the keyframes of `AnimationCurve.Linear`.
    Array(Vec<FieldDefault>),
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

    // `None` after an instruction the evaluator doesn't model: the stack depth is lost.
    let mut stack = Some(Vec::new());
    for (i, instruction) in instructions.iter().enumerate() {
        if let Instruction::StoreField { param0: field, .. }
        | Instruction::StoreFieldSkipNullCheck(field) = instruction
        {
            let name = field_name(res, field).to_string();
            let value = match stack.as_mut().map(|stack| (stack.pop(), stack.pop())) {
                Some((Some(value), Some(Slot::This))) => value.into_default(),
                // a store into an object the stack still holds copies of, e.g.
                // `newobj FsmAnimationCurve; dup; …; stfld FsmAnimationCurve::curve`
                Some((Some(_), Some(_))) => {
                    stack = None;
                    continue;
                }
                Some(_) => {
                    return Err(invalid_data(format!(
                        "IL stack underflow at stfld {name} in {}",
                        res[ctor].name
                    )));
                }
                None => match instructions[..i] {
                    [.., Instruction::LoadArgument(0), ref value] => window_value(res, value)?,
                    _ => Some(FieldDefault::Unknown),
                },
            };
            let value = if branches {
                Some(FieldDefault::Unknown)
            } else {
                value
            };
            out.insert(name, value);
            continue;
        }

        if let Some(current) = stack.as_mut() {
            let modeled = step(res, ty, instruction, current, out)?;
            if !modeled {
                stack = None;
            }
        }
    }
    Ok(())
}

/// A value on the IL evaluation stack of a constructor.
#[derive(Debug, Clone)]
pub(crate) enum Slot {
    /// `ldarg.0`
    This,
    /// `null`, `new T()` and `Array.Empty<T>()`, which serialize like a missing field.
    Reset,
    Value(FieldDefault),
}

impl Slot {
    fn into_default(self) -> Option<FieldDefault> {
        match self {
            Slot::This => Some(FieldDefault::Unknown),
            Slot::Reset => None,
            Slot::Value(value) => Some(value),
        }
    }
}

/// Apply `instruction` to `stack`; `false` if the evaluator doesn't model it.
fn step(
    res: &Resolution,
    ty: TypeIndex,
    instruction: &Instruction,
    stack: &mut Vec<Slot>,
    out: &mut Assignments,
) -> Result<bool, io::Error> {
    match instruction {
        Instruction::LoadArgument(0) => stack.push(Slot::This),
        Instruction::Duplicate => match stack.last() {
            Some(top) => stack.push(top.clone()),
            None => return Ok(false),
        },
        Instruction::Pop => {
            if stack.pop().is_none() {
                return Ok(false);
            }
        }
        Instruction::NewObject(ctor) => {
            let callee = Callee::new(res, ctor)?;
            if !pop_n(stack, callee.parameters) {
                return Ok(false);
            }
            stack.push(match callee.parameters {
                0 => Slot::Reset,
                _ => Slot::Value(FieldDefault::Unknown),
            });
        }
        Instruction::Call {
            param0: MethodSource::User(UserMethod::Definition(callee)),
            ..
        } if callee.parent_type() == ty && res[*callee].name == ".ctor" => {
            let parameters = res
                .method_signature(*callee)
                .map_err(invalid_data)?
                .parameters
                .len();
            if !pop_n(stack, parameters + 1) {
                return Ok(false);
            }
            assignments_of(res, ty, *callee, out)?;
        }
        Instruction::Call { param0: source, .. }
        | Instruction::CallVirtual { param0: source, .. } => {
            let callee = Callee::new(res, method_of(source))?;
            let Some(args) = stack
                .len()
                .checked_sub(callee.parameters)
                .map(|start| stack.split_off(start))
            else {
                return Ok(false);
            };
            if callee.instance && stack.pop().is_none() {
                return Ok(false);
            }
            if callee.returns {
                let result = match &callee.type_name {
                    Some(type_name) if !callee.instance => {
                        crate::builtins::call(type_name, &callee.name, &args)
                    }
                    _ => None,
                };
                stack.push(result.unwrap_or(Slot::Value(FieldDefault::Unknown)));
            }
        }
        other => match constant(other) {
            Some(value) => stack.push(Slot::Value(value)),
            None if matches!(other, Instruction::LoadNull) => stack.push(Slot::Reset),
            None => return Ok(false),
        },
    }
    Ok(true)
}

fn pop_n(stack: &mut Vec<Slot>, n: usize) -> bool {
    match stack.len().checked_sub(n) {
        Some(len) => {
            stack.truncate(len);
            true
        }
        None => false,
    }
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

/// The value of a constant-loading instruction; `None` for `ldnull` and every other instruction.
fn constant(instruction: &Instruction) -> Option<FieldDefault> {
    Some(match instruction {
        Instruction::LoadConstantInt32(v) => FieldDefault::Int((*v).into()),
        Instruction::LoadConstantInt64(v) => FieldDefault::Int(*v),
        Instruction::LoadConstantFloat32(v) => FieldDefault::Float((*v).into()),
        Instruction::LoadConstantFloat64(v) => FieldDefault::Float(*v),
        Instruction::LoadString(utf16) => FieldDefault::String(String::from_utf16_lossy(utf16)),
        _ => return None,
    })
}

/// The value `ldarg.0; <instruction>; stfld` stores, without the stack before it.
fn window_value(
    res: &Resolution,
    instruction: &Instruction,
) -> Result<Option<FieldDefault>, io::Error> {
    Ok(match instruction {
        Instruction::LoadNull => None,
        Instruction::NewObject(ctor) if Callee::new(res, ctor)?.parameters == 0 => None,
        other => Some(constant(other).unwrap_or(FieldDefault::Unknown)),
    })
}

fn method_of(source: &MethodSource) -> &UserMethod {
    match source {
        MethodSource::User(method) => method,
        MethodSource::Generic(generic) => &generic.base,
    }
}

struct Callee {
    /// Full name of the declaring type, e.g. `UnityEngine.Vector3`.
    type_name: Option<String>,
    name: String,
    parameters: usize,
    instance: bool,
    returns: bool,
}

impl Callee {
    fn new(res: &Resolution, method: &UserMethod) -> Result<Callee, io::Error> {
        let (type_name, name, signature) = match method {
            UserMethod::Definition(idx) => (
                Some(res[idx.parent_type()].type_name()),
                &res[*idx].name,
                res.method_signature(*idx).map_err(invalid_data)?,
            ),
            UserMethod::Reference(idx) => (
                match &res[*idx].parent {
                    MethodReferenceParent::Type(ty) => crate::generator::method_type_name(ty, res),
                    _ => None,
                },
                &res[*idx].name,
                res.method_ref_signature(*idx).map_err(invalid_data)?,
            ),
        };
        Ok(Callee {
            type_name,
            name: name.to_string(),
            parameters: signature.parameters.len(),
            instance: signature.instance,
            returns: signature.return_type.1.is_some(),
        })
    }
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
