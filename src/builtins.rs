// TODO(ai-review): review for style and correctness
//! Results of the Unity and BCL methods that field initializers call, computed without running them.
//! Each entry mirrors the method's C# source in UnityEngine.CoreModule; f32 math like the engine.
use crate::defaults::{FieldDefault, FieldDefaults, Slot};

/// `None` for a call without a known result.
pub(crate) fn call(type_name: &str, method: &str, args: &[Slot]) -> Option<Slot> {
    let args: Vec<&FieldDefault> = args
        .iter()
        .map(|arg| match arg {
            Slot::Value(value) => Some(value),
            _ => None,
        })
        .collect::<Option<_>>()?;

    let value = match (type_name, method, args.as_slice()) {
        ("System.Array", "Empty", []) => return Some(Slot::Reset),
        ("UnityEngine.Vector3", "get_one", []) => vector(&[("x", 1.0), ("y", 1.0), ("z", 1.0)]),
        ("UnityEngine.Vector3", "op_Multiply", [FieldDefault::Float(d), v]) => {
            let [x, y, z] = components(v, ["x", "y", "z"])?;
            let d = *d as f32;
            vector(&[("x", x * d), ("y", y * d), ("z", z * d)])
        }
        ("UnityEngine.Vector2", "op_Implicit", [v]) => {
            let [x, y, _] = components(v, ["x", "y", "z"])?;
            vector(&[("x", x), ("y", y)])
        }
        ("UnityEngine.AnimationCurve", "Linear" | "EaseInOut", [t0, v0, t1, v1]) => {
            let [t0, v0, t1, v1] = [t0, v0, t1, v1].map(|arg| float(arg));
            let (t0, v0, t1, v1) = (t0?, v0?, t1?, v1?);
            let keys = if t0 == t1 {
                vec![keyframe(t0, v0, 0.0, 0.0)]
            } else {
                let slope = match method {
                    "Linear" => (v1 - v0) / (t1 - t0),
                    _ => 0.0,
                };
                vec![keyframe(t0, v0, 0.0, slope), keyframe(t1, v1, slope, 0.0)]
            };
            animation_curve(keys)
        }
        _ => return None,
    };
    Some(Slot::Value(value))
}

/// The value Unity serializes for a null or default-constructed field of type `type_name`.
pub(crate) fn type_default(type_name: &str) -> Option<FieldDefault> {
    match type_name {
        "AnimationCurve" => Some(animation_curve(Vec::new())),
        _ => None,
    }
}

fn float(value: &FieldDefault) -> Option<f32> {
    match value {
        FieldDefault::Float(f) => Some(*f as f32),
        _ => None,
    }
}

fn components<const N: usize>(value: &FieldDefault, names: [&str; N]) -> Option<[f32; N]> {
    let FieldDefault::Fields(fields) = value else {
        return None;
    };
    let mut out = [0.0; N];
    for (slot, name) in out.iter_mut().zip(names) {
        *slot = float(fields.0.get(name)?)?;
    }
    Some(out)
}

fn vector(components: &[(&str, f32)]) -> FieldDefault {
    fields(
        components
            .iter()
            .map(|&(name, value)| (name, FieldDefault::Float(value.into()))),
    )
}

/// `new Keyframe(time, value, inTangent, outTangent)`, whose weights are zero.
fn keyframe(time: f32, value: f32, in_slope: f32, out_slope: f32) -> FieldDefault {
    vector(&[
        ("time", time),
        ("value", value),
        ("inSlope", in_slope),
        ("outSlope", out_slope),
    ])
}

/// `new AnimationCurve(keys)`; the infinity and rotation order values as in Silksong's TubeTravelMapPiece.appearFadeCurve.
fn animation_curve(keys: Vec<FieldDefault>) -> FieldDefault {
    fields([
        ("m_Curve", FieldDefault::Array(keys)),
        ("m_PreInfinity", FieldDefault::Int(2)),
        ("m_PostInfinity", FieldDefault::Int(2)),
        ("m_RotationOrder", FieldDefault::Int(4)),
    ])
}

fn fields<'a>(entries: impl IntoIterator<Item = (&'a str, FieldDefault)>) -> FieldDefault {
    FieldDefault::Fields(FieldDefaults(
        entries
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    ))
}
