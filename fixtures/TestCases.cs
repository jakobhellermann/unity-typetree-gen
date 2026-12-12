// One class per type-tree test case. The Rust generator's output for
// each is compared against TypeTreeGeneratorAPI (AssetsTools/…) as the
// reference. Keep each case focused on one behaviour.
using System;
using System.Collections.Generic;
using UnityEngine;

namespace Fixtures
{
    // Primitive scalar fields (and their alignment).
    public class Primitives : MonoBehaviour
    {
        public bool b;
        public byte u8;
        public sbyte i8;
        public short i16;
        public ushort u16;
        public int i32;
        public uint u32;
        public long i64;
        public ulong u64;
        public float f32;
        public double f64;
        public char c;
    }

    public enum ByteEnum : byte { A, B }
    public enum SByteEnum : sbyte { A, B }
    public enum ShortEnum : short { A, B }
    public enum UShortEnum : ushort { A, B }
    public enum IntEnum { A, B }
    public enum UIntEnum : uint { A, B }
    public enum LongEnum : long { A, B }    // Int64 → not serializable, must be skipped
    public enum ULongEnum : ulong { A, B }  // UInt64 → not serializable, must be skipped

    public class Enums : MonoBehaviour
    {
        public ByteEnum be;
        public SByteEnum sbe;
        public ShortEnum she;
        public UShortEnum ushe;
        public IntEnum ie;
        public UIntEnum uie;
        public LongEnum le;
        public ULongEnum ule;
    }

    [Flags]
    public enum FlagsEnum { None = 0, Red = 1, Green = 2, Blue = 4, All = Red | Green | Blue }
    public enum ExplicitEnum : short { Neg = -1, Zero = 0, AlsoZero = 0, Big = 1000 }

    [Serializable]
    public class EnumHolder
    {
        public IntEnum inner;
        public int notAnEnum;
    }

    // Input for the `field_enums` test.
    public class EnumFields : MonoBehaviour
    {
        public FlagsEnum flags;
        public ExplicitEnum explicitValues;
        public IntEnum[] array;
        public List<UIntEnum> list;
        public EnumHolder holder;
        public List<EnumHolder> holders;
        public Navigation.Mode nested;
        public LongEnum skipped;
        public int plain;
    }

    // Inputs for the `field_defaults` test.
    public class DefaultsBase : MonoBehaviour
    {
        public int baseValue = 3;
        public float overridden = 1f;
    }

    [Serializable]
    public class DefaultsHolder
    {
        public int value = 7;
        public int zero;
    }

    public class Defaults : DefaultsBase
    {
        public bool flag = true;
        public bool unset;
        public int number = -5;
        public long big = 1L << 40;
        public float ratio = 0.5f;
        public double precise = 0.25;
        public string text = "hi";
        public IntEnum enumValue = IntEnum.B;
        public List<int> list = new List<int>();
        public Vector3 computed = new Vector3 { x = 1 };
        public DefaultsHolder holder = new DefaultsHolder();
        public DefaultsHolder[] holders;
        [SerializeField] private bool privateFlag = true;

        public Defaults()
        {
            overridden = 2f;
        }
    }

    public class ChainedDefaults : MonoBehaviour
    {
        public int initialized = 1;
        public int fromParameter;

        public ChainedDefaults() : this(5) { }

        public ChainedDefaults(int fromParameter)
        {
            this.fromParameter = fromParameter;
        }
    }

    public class BranchingDefaults : MonoBehaviour
    {
        private static bool condition;
        public int conditional;

        public BranchingDefaults()
        {
            if (condition) conditional = 1;
        }
    }

    public class CallingDefaults : MonoBehaviour
    {
        public int fromInit;
        public int initialized = 2;
        public int afterVirtual;
        public int untouched;

        public CallingDefaults()
        {
            Setup();
            Init();
            afterVirtual = 3;
        }

        private void Init()
        {
            fromInit = 5;
        }

        protected virtual void Setup() { }
    }

    public class LostCallingDefaults : MonoBehaviour
    {
        private static int created;
        public int fromInit;

        public LostCallingDefaults()
        {
            created++;
            Init();
        }

        private void Init()
        {
            fromInit = 7;
        }
    }

    public class TrackedDefaults : MonoBehaviour
    {
        public List<int> filled = new List<int>();
        public List<int> empty = new List<int>();
        public int[] sized = new int[2];
        public int[] none = new int[0];
        public Vector3 local;
        public int afterLocal;

        public TrackedDefaults()
        {
            filled.Add(1);
            var v = new Vector3();
            v.x = 1;
            local = v;
            afterLocal = 6;
        }
    }

    public static class DefaultsRegistry
    {
        public static void Add(object o) { }
    }

    public class EscapingDefaults : MonoBehaviour
    {
        public int before = 1;
        public int untouched;
        public int after;

        public EscapingDefaults()
        {
            DefaultsRegistry.Add(this);
            after = 2;
        }
    }

    public class ResetBase : MonoBehaviour
    {
        public int fromBaseReset;

        public virtual void Reset()
        {
            fromBaseReset = 1;
        }
    }

    public class ResetDefaults : ResetBase
    {
        public int initialized = 5;
        public int fromReset;

        public override void Reset()
        {
            fromReset = 2;
            initialized = 0;
        }
    }

    public class InheritedResetDefaults : ResetBase
    {
        public int own = 3;
    }

    [Serializable]
    public class SetterHolder
    {
        public int value;
        public int Value { set { this.value = value; } }
    }

    public class SetterDefaults : MonoBehaviour
    {
        public SetterHolder holder = new SetterHolder { Value = 3 };
        public int after = 4;
    }

    public class BuiltinDefaults : MonoBehaviour
    {
        public Vector2 scaled = 0.25f * Vector3.one;
        public AnimationCurve linear = AnimationCurve.Linear(0f, 1f, 2f, 0f);
        public AnimationCurve easeInOut = AnimationCurve.EaseInOut(0f, 0f, 1f, 1f);
        public AnimationCurve point = AnimationCurve.Linear(1f, 2f, 1f, 3f);
        public int[] empty = Array.Empty<int>();
        public AnimationCurve unset;
        public AnimationCurve constructed = new AnimationCurve();
        public List<AnimationCurve> curves;
    }

    public class Strings : MonoBehaviour
    {
        public string s;
    }

    // A field whose type is an enum nested inside a struct in another assembly
    // (UnityEngine.Navigation.Mode). Resolving it requires following the nested
    // type's enclosing type reference across the assembly boundary.
    public class NestedEnumField : MonoBehaviour
    {
        public Navigation.Mode mode;
    }

    // PPtr: fields deriving from UnityEngine.Object.
    public class Pointers : MonoBehaviour
    {
        public GameObject go;
        public Transform tr;
        public Material mat;
        public Texture2D tex;
        public Pointers self; // self-ref via UEObject → allowed as PPtr
    }

    // Built-in Unity value types with hardcoded templates.
    public class SpecialTypes : MonoBehaviour
    {
        public Vector2 v2;
        public Vector3 v3;
        public Vector4 v4;
        public Quaternion q;
        public Vector2Int v2i;
        public Vector3Int v3i;
        public Color col;
        public Color32 col32;
        public Rect rect;
        public Bounds bounds;
        public BoundsInt boundsInt;
        public LayerMask mask;
        public RectOffset rectOffset;
        public AnimationCurve curve;
        public Gradient gradient;
        public GUIStyle guiStyle;
    }

    public class Arrays : MonoBehaviour
    {
        public int[] ints;
        public float[] floats;
        public string[] strings;
        public GameObject[] gos;
        public Vector3[] verts;
    }

    // Unity does not serialize multidimensional arrays; only single-dimensional
    // ones. `before`/`after` bracket them so an over-counted tree would desync.
    public class MultidimArrays : MonoBehaviour
    {
        public int before;
        public int[,] multiInt;
        public float[,] multiFloat;
        public int[] oneD;
        public int after;
    }

    public class Lists : MonoBehaviour
    {
        public List<int> ints;
        public List<string> strings;
        public List<GameObject> gos;
        public List<Vector3> verts;
    }

    [Serializable]
    public struct InnerStruct
    {
        public int a;
        public float b;
        public Vector3 v;
    }

    [Serializable]
    public class InnerClass
    {
        public string name;
        public int[] values;
    }

    public class NestedSerializable : MonoBehaviour
    {
        public InnerStruct s;
        public InnerClass c;
        public List<InnerStruct> many;
    }

    // Field selection rules.
    public class FieldVisibility : MonoBehaviour
    {
        public int serializedPublic;
        [SerializeField] private int serializedPrivate;
        private int ignoredPrivate;
        [NonSerialized] public int ignoredNonSerialized;
        public static int ignoredStatic;
        public readonly int ignoredReadonly;
        public const int ignoredConst = 5;
        [HideInInspector] public int hiddenButSerialized;
    }

    public class Inheritance : Primitives
    {
        public int extra;
    }

    public interface IPayload { }

    [Serializable]
    public class Payload : IPayload
    {
        public int amount;
        public string label;
    }

    // [SerializeReference] fields serialize as `managedReference` and append a
    // `references` ManagedReferencesRegistry to the type.
    public class ManagedRefs : MonoBehaviour
    {
        [SerializeReference] public IPayload single;
        [SerializeReference] public List<IPayload> many;
    }

    // Held by [SerializeReference] fields only: its own references go into the host's registry.
    [Serializable]
    public class ReferencedHolder
    {
        [SerializeReference] public IPayload inner;
        public int count;
    }

    public class CustomData : ScriptableObject
    {
        public int amount;
    }

    [Serializable]
    public class Holder<T>
    {
        public T value;
        public int tag;
    }

    // Generic serializable types (Unity 2020+): the `value` field's open type
    // parameter must be solidified to the concrete argument.
    public class Generics : MonoBehaviour
    {
        public Holder<int> i;
        public Holder<Vector3> v;
        public Holder<GameObject> go;
    }

    // Fields whose type derives from UnityEngine.Object via a base class in
    // another assembly must still serialize as PPtr (cross-assembly base walk).
    public class ScriptableRefs : MonoBehaviour
    {
        public CustomData data;
        public CustomData[] many;
    }

    // Gap 1: a type argument that is itself a collection. The `value` field of
    // Holder<int[]> / Holder<List<int>> must be unwrapped to a vector after the
    // open parameter T is substituted to the concrete (collection) argument.
    public class GenericCollectionArg : MonoBehaviour
    {
        public Holder<int[]> arr;
        public Holder<List<int>> list;
    }

    [Serializable]
    public class Base<T>
    {
        public T base_value;
        public int base_tag;
    }

    [Serializable]
    public class Derived<T> : Base<T>
    {
        public T derived_value;
    }

    // Gap 2: a generic base class binding its own parameter (Derived<T> : Base<T>).
    // The substitution T->float must propagate into Base's `base_value` field.
    public class GenericInheritance : MonoBehaviour
    {
        public Derived<float> d;
    }

    // Gap 3: a two-parameter generic defined in *another* assembly
    // (UnityEngine.SerializedDict<K,V> in the CoreModule stub), instantiated here
    // with two distinct arguments. Both `keyData` (List<K> -> List<GameObject>)
    // and `valueData` (List<V> -> List<int>) must resolve; a bug in per-parameter
    // substitution across the assembly boundary drops the first.
    // Mirrors RCGMaker's SerializedDictionary<AnimationClip,String>.
    public class TwoParamGeneric : MonoBehaviour
    {
        public SerializedDict<GameObject, int> dict;
    }

    [Serializable]
    public class Outer
    {
        [Serializable]
        public class Inner
        {
            public int x;
            public float y;
        }

        // A nested MonoBehaviour — must NOT appear in monobehaviour_definitions
        // because Mono.Cecil's Types only yields top-level types.
        public class NestedMonoBehaviour : MonoBehaviour { }

        public Inner inner;
        public int tag;
    }

    // Gap 3: a nested type referenced via `Outer/Inner` in metadata. The field
    // `inner` must resolve to the nested definition and read its fields.
    public class NestedTypes : MonoBehaviour
    {
        public Outer outer;
    }
}
