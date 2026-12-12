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
#[derive(Debug, Clone, Default)]
pub(crate) struct Assignments {
    fields: HashMap<String, Option<FieldDefault>>,
    /// A call the evaluator doesn't follow may have assigned any field not listed.
    opaque: bool,
}

impl Assignments {
    /// `None` when the field keeps its zero value.
    pub(crate) fn get(&self, name: &str) -> Option<FieldDefault> {
        match self.fields.get(name) {
            Some(value) => value.clone(),
            None if self.opaque => Some(FieldDefault::Unknown),
            None => None,
        }
    }

    /// `later` ran after `self`, e.g. a derived constructor's body after the base constructor.
    pub(crate) fn then(&mut self, later: &Assignments) {
        if later.opaque {
            self.make_opaque();
        }
        self.fields
            .extend(later.fields.iter().map(|(k, v)| (k.clone(), v.clone())));
    }

    /// Code the evaluator doesn't follow may have assigned any field, also the ones known so far.
    fn make_opaque(&mut self) {
        for value in self.fields.values_mut() {
            *value = Some(FieldDefault::Unknown);
        }
        self.opaque = true;
    }
}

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

    let mut out = Assignments::default();
    if let Some((ctor, _)) = parameterless {
        assignments_of(res, ty, ctor, &mut out, &mut Vec::new())?;
    }
    Ok(out)
}

/// Assignments of `def`'s own parameterless instance method `name`; `None` if `def` doesn't
/// implement one.
pub(crate) fn method_assignments(
    res: &Resolution,
    def: &TypeDefinition,
    name: &str,
) -> Result<Option<Assignments>, io::Error> {
    let ty = type_index(res, def)?;
    let mut candidates = Vec::new();
    for (idx, method) in res.enumerate_methods(ty) {
        if method.name == name && !method.abstract_member {
            let signature = res.method_signature(idx).map_err(invalid_data)?;
            if signature.instance && signature.parameters.is_empty() {
                candidates.push(idx);
            }
        }
    }
    let [method] = candidates[..] else {
        return Ok(None);
    };

    let mut out = Assignments::default();
    assignments_of(res, ty, method, &mut out, &mut Vec::new())?;
    Ok(Some(out))
}

/// Assignments to `this` in `method`, a constructor of `ty` or a method it calls on `this`.
fn assignments_of(
    res: &Resolution,
    ty: TypeIndex,
    method: MethodIndex,
    out: &mut Assignments,
    calling: &mut Vec<MethodIndex>,
) -> Result<(), io::Error> {
    if calling.contains(&method) {
        out.make_opaque();
        return Ok(());
    }
    calling.push(method);

    let instructions = &res.method_body(method).map_err(invalid_data)?.instructions;
    let branches = instructions.iter().any(is_branch);

    // `None` after an instruction the evaluator doesn't model: the stack depth is lost.
    let mut machine = Some(Machine {
        res,
        ty,
        method,
        stack: Vec::new(),
        locals: HashMap::new(),
        objects: Vec::new(),
    });
    for (i, instruction) in instructions.iter().enumerate() {
        let Some(current) = machine.as_mut() else {
            lost_mode(res, ty, instructions, i, branches, out, calling)?;
            continue;
        };
        if !current.step(instruction, branches, out, calling)? {
            machine = None;
            lost_mode(res, ty, instructions, i, branches, out, calling)?;
        }
    }

    calling.pop();
    Ok(())
}

/// After the stack model is lost: `ldarg.0; <constant>; stfld` still stores a known value, and a
/// call is only followed when `ldarg.0` directly before it makes `this` its receiver.
fn lost_mode(
    res: &Resolution,
    ty: TypeIndex,
    instructions: &[Instruction],
    i: usize,
    branches: bool,
    out: &mut Assignments,
    calling: &mut Vec<MethodIndex>,
) -> Result<(), io::Error> {
    match &instructions[i] {
        Instruction::StoreField { param0: field, .. } => {
            let value = match instructions[..i] {
                [.., Instruction::LoadArgument(0), ref value] if !branches => {
                    window_value(res, value)?
                }
                _ => Some(FieldDefault::Unknown),
            };
            out.fields.insert(field_name(res, field).to_string(), value);
        }
        Instruction::Call { param0: source, .. }
        | Instruction::CallVirtual { param0: source, .. } => {
            let user_method = method_of(source);
            let callee = Callee::new(res, user_method)?;
            if callee.instance {
                let on_this = callee.name == ".ctor"
                    || callee.parameters == 0
                        && matches!(instructions[..i], [.., Instruction::LoadArgument(0)]);
                if on_this {
                    call_on_this(res, ty, user_method, &callee.name, out, calling)?;
                } else {
                    out.make_opaque();
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// A method `this` calls on itself may assign any of its fields.
fn call_on_this(
    res: &Resolution,
    ty: TypeIndex,
    method: &UserMethod,
    name: &str,
    out: &mut Assignments,
    calling: &mut Vec<MethodIndex>,
) -> Result<(), io::Error> {
    match method {
        // a base class constructor's assignments come from that class
        UserMethod::Definition(idx) if name == ".ctor" && idx.parent_type() != ty => {}
        UserMethod::Reference(_) if name == ".ctor" => {}
        UserMethod::Definition(idx) if name == ".ctor" || !res[*idx].virtual_member => {
            assignments_of(res, ty, *idx, out, calling)?;
        }
        _ => out.make_opaque(),
    }
    Ok(())
}

/// A value on the IL evaluation stack of a constructor.
#[derive(Debug, Clone)]
pub(crate) enum Slot {
    /// `ldarg.0`
    This,
    /// `null` and `Array.Empty<T>()`, which serialize like a missing field.
    Null,
    /// An object `newobj` or `newarr` created in this method; `dup` copies the index, not the object.
    Object(usize),
    /// The object a field of `this` holds, from `ldarg.0; ldfld`.
    Field(String),
    /// The address of a local, from `ldloca`.
    LocalAddress(u16),
    Value(FieldDefault),
}

#[derive(Default)]
struct Object {
    /// Changed after `newobj`, e.g. by a property setter, so not default-constructed.
    mutated: bool,
    /// Fields of `this` the object was stored into.
    stored_in: Vec<String>,
}

struct Machine<'r> {
    res: &'r Resolution<'r>,
    ty: TypeIndex,
    method: MethodIndex,
    stack: Vec<Slot>,
    locals: HashMap<u16, Slot>,
    objects: Vec<Object>,
}

impl Machine<'_> {
    fn pop(&mut self) -> Result<Slot, io::Error> {
        self.stack.pop().ok_or_else(|| {
            invalid_data(format!(
                "IL stack underflow in {}",
                self.res[self.method].name
            ))
        })
    }

    fn pop_n(&mut self, n: usize) -> Result<Vec<Slot>, io::Error> {
        let start = self.stack.len().checked_sub(n).ok_or_else(|| {
            invalid_data(format!(
                "IL stack underflow in {}",
                self.res[self.method].name
            ))
        })?;
        Ok(self.stack.split_off(start))
    }

    fn new_object(&mut self) -> Slot {
        self.objects.push(Object::default());
        Slot::Object(self.objects.len() - 1)
    }

    /// `slot` may be changed by code the machine doesn't follow, e.g. a setter, or passed on.
    fn mutate(&mut self, slot: &Slot, out: &mut Assignments) {
        match slot {
            Slot::This => out.make_opaque(),
            Slot::Object(id) => {
                let object = &mut self.objects[*id];
                object.mutated = true;
                for field in &object.stored_in {
                    out.fields
                        .insert(field.clone(), Some(FieldDefault::Unknown));
                }
            }
            Slot::Field(field) => {
                out.fields
                    .insert(field.clone(), Some(FieldDefault::Unknown));
            }
            Slot::LocalAddress(local) => {
                self.locals
                    .insert(*local, Slot::Value(FieldDefault::Unknown));
            }
            Slot::Null | Slot::Value(_) => {}
        }
    }

    /// The default of a field of `this` that `value` is stored into.
    fn store(&mut self, field: String, value: Slot, out: &mut Assignments) {
        let default = match &value {
            Slot::Null => None,
            Slot::Object(id) => {
                self.objects[*id].stored_in.push(field.clone());
                (self.objects[*id].mutated).then_some(FieldDefault::Unknown)
            }
            Slot::Value(value) => Some(value.clone()),
            Slot::This | Slot::Field(_) | Slot::LocalAddress(_) => {
                self.mutate(&value, out);
                Some(FieldDefault::Unknown)
            }
        };
        out.fields.insert(field, default);
    }

    /// Apply `instruction`; `false` if the machine doesn't model it.
    fn step(
        &mut self,
        instruction: &Instruction,
        branches: bool,
        out: &mut Assignments,
        calling: &mut Vec<MethodIndex>,
    ) -> Result<bool, io::Error> {
        let res = self.res;
        let unknown = || Slot::Value(FieldDefault::Unknown);
        match instruction {
            Instruction::LoadArgument(0) => self.stack.push(Slot::This),
            Instruction::LoadStaticField { .. } => self.stack.push(unknown()),
            Instruction::LoadNull => self.stack.push(Slot::Null),
            Instruction::Duplicate => {
                let top = self.pop()?;
                self.stack.push(top.clone());
                self.stack.push(top);
            }
            Instruction::Pop => {
                self.pop()?;
            }
            Instruction::LoadLocal(local) => {
                let value = self.locals.get(local).cloned().unwrap_or_else(unknown);
                self.stack.push(value);
            }
            Instruction::StoreLocal(local) => {
                let value = self.pop()?;
                self.locals.insert(*local, value);
            }
            Instruction::LoadLocalAddress(local) => self.stack.push(Slot::LocalAddress(*local)),
            Instruction::InitializeForObject(_) => {
                let address = self.pop()?;
                self.mutate(&address, out);
            }
            Instruction::LoadField { param0: field, .. } => {
                let value = match self.pop()? {
                    Slot::This => Slot::Field(field_name(res, field).to_string()),
                    _ => unknown(),
                };
                self.stack.push(value);
            }
            Instruction::StoreField { param0: field, .. } => {
                let value = self.pop()?;
                let receiver = self.pop()?;
                if let Slot::This = receiver {
                    let name = field_name(res, field).to_string();
                    if branches {
                        self.mutate(&value, out);
                        out.fields.insert(name, Some(FieldDefault::Unknown));
                    } else {
                        self.store(name, value, out);
                    }
                } else {
                    self.mutate(&receiver, out);
                    self.mutate(&value, out);
                }
            }
            Instruction::StoreStaticField { .. } => {
                let value = self.pop()?;
                self.mutate(&value, out);
            }
            Instruction::NewArray(_) => {
                let array = match self.pop()? {
                    Slot::Value(FieldDefault::Int(0)) => self.new_object(),
                    _ => unknown(),
                };
                self.stack.push(array);
            }
            Instruction::StoreElement { .. } | Instruction::StoreElementPrimitive { .. } => {
                let value = self.pop()?;
                self.pop()?;
                let array = self.pop()?;
                self.mutate(&array, out);
                self.mutate(&value, out);
            }
            Instruction::NewObject(ctor) => {
                let callee = Callee::new(res, ctor)?;
                for arg in self.pop_n(callee.parameters)? {
                    self.mutate(&arg, out);
                }
                let object = match callee.parameters {
                    0 => self.new_object(),
                    _ => unknown(),
                };
                self.stack.push(object);
            }
            Instruction::Call { param0: source, .. }
            | Instruction::CallVirtual { param0: source, .. } => {
                let user_method = method_of(source);
                let callee = Callee::new(res, user_method)?;
                let args = self.pop_n(callee.parameters)?;
                for arg in &args {
                    self.mutate(arg, out);
                }
                if callee.instance {
                    match self.pop()? {
                        Slot::This => {
                            call_on_this(res, self.ty, user_method, &callee.name, out, calling)?
                        }
                        receiver => self.mutate(&receiver, out),
                    }
                }
                if callee.returns {
                    let result = match &callee.type_name {
                        Some(type_name) if !callee.instance => {
                            crate::builtins::call(type_name, &callee.name, &args)
                        }
                        _ => None,
                    };
                    self.stack.push(result.unwrap_or_else(unknown));
                }
            }
            Instruction::BoxValue(_) | Instruction::Convert(_) => {
                let value = self.pop()?;
                self.mutate(&value, out);
                self.stack.push(unknown());
            }
            other => match constant(other) {
                Some(value) => self.stack.push(Slot::Value(value)),
                None => return Ok(false),
            },
        }
        Ok(true)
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
