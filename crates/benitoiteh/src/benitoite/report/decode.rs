//! 検査の報告を必要な型だけに直接読み、使わない値は構築しない（設計書 04-01）。

use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeSet;
use std::fmt;

use super::{ApprovalSource, ContentHash, Diagnostic, Effect, text};
use crate::benitoite::bounds::{
    self, Family, Host, HostIpKind, HostNameKind, PathKind, Ports, Scope,
};

// 状態ごとに使わない欄が異なる。型の違う値も消費してから不在として扱うことで、
// ok の diagnostics や、組み込みソースのハッシュに新しい受け入れ条件を加えない。
#[derive(Default)]
/// 受け入れの判定に使う文字列・整数・真偽値だけを保持する。
pub(in crate::benitoite) enum Scalar {
    #[default]
    Other,
    String(String),
    Unsigned(u64),
    Bool(bool),
}
impl Scalar {
    /// 文字列であった値を返す。
    pub(in crate::benitoite) fn string(&self) -> Option<&str> {
        if let Self::String(s) = self {
            Some(s)
        } else {
            None
        }
    }
    /// 符号なし整数であった値を返す。
    pub(in crate::benitoite) fn unsigned(&self) -> Option<u64> {
        if let Self::Unsigned(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    /// 真偽値であった値を返す。
    pub(in crate::benitoite) fn boolean(&self) -> Option<bool> {
        if let Self::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
}

fn skip_seq<'de, A: SeqAccess<'de>>(mut seq: A) -> Result<(), A::Error> {
    while seq.next_element::<IgnoredAny>()?.is_some() {}
    Ok(())
}
fn skip_map<'de, A: MapAccess<'de>>(mut map: A) -> Result<(), A::Error> {
    while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}
macro_rules! ignore_scalars {
    () => {
        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(Default::default())
        }
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
            Ok(Default::default())
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
            Ok(Default::default())
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
            Ok(Default::default())
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
            Ok(Default::default())
        }
        fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
            Ok(Default::default())
        }
    };
}
impl<'de> Deserialize<'de> for Scalar {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ScalarVisitor;
        impl<'de> Visitor<'de> for ScalarVisitor {
            type Value = Scalar;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(text::REPORT_JSON)
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Scalar, E> {
                Ok(Scalar::Other)
            }
            fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<Scalar, E> {
                Ok(Scalar::Bool(b))
            }
            fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<Scalar, E> {
                Ok(Scalar::Unsigned(n))
            }
            fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<Scalar, E> {
                Ok(u64::try_from(n).map_or(Scalar::Other, Scalar::Unsigned))
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Scalar, E> {
                Ok(Scalar::Other)
            }
            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Scalar, E> {
                Ok(Scalar::String(s.into()))
            }
            fn visit_string<E: serde::de::Error>(self, s: String) -> Result<Scalar, E> {
                Ok(Scalar::String(s))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<Scalar, A::Error> {
                skip_seq(a)?;
                Ok(Scalar::Other)
            }
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<Scalar, A::Error> {
                skip_map(a)?;
                Ok(Scalar::Other)
            }
        }
        d.deserialize_any(ScalarVisitor)
    }
}

/// 名前の分かった欄だけを読み取るオブジェクト。
pub(in crate::benitoite) trait Fields: Default {
    fn field<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error>;
}
/// オブジェクト以外の値は保持せず、型が違った印だけを残す。
pub(in crate::benitoite) struct Object<T>(pub Option<T>);
impl<T> Default for Object<T> {
    fn default() -> Self {
        Self(None)
    }
}
impl<'de, T: Fields> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Fields> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(text::REPORT_JSON)
            }
            ignore_scalars!();
            fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
                skip_seq(a)?;
                Ok(Object(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut value = T::default();
                while let Some(key) = map.next_key::<String>()? {
                    value.field(&key, &mut map)?;
                }
                Ok(Object(Some(value)))
            }
        }
        d.deserialize_any(ObjectVisitor(std::marker::PhantomData))
    }
}

/// 要素の構造体を配列全体に保持せず、要る情報だけを集計する。
pub(in crate::benitoite) trait Fold: Default {
    type Item: for<'de> Deserialize<'de>;
    fn push(&mut self, item: Self::Item);
}
/// 配列を逐次読み、要素数に比例する中間の木を作らない。
pub(in crate::benitoite) struct Array<T>(pub Option<T>);
impl<T> Default for Array<T> {
    fn default() -> Self {
        Self(None)
    }
}
impl<'de, T: Fold> Deserialize<'de> for Array<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ArrayVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Fold> Visitor<'de> for ArrayVisitor<T> {
            type Value = Array<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(text::REPORT_JSON)
            }
            ignore_scalars!();
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
                skip_map(a)?;
                Ok(Array(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut value = T::default();
                while let Some(item) = seq.next_element::<T::Item>()? {
                    value.push(item);
                }
                Ok(Array(Some(value)))
            }
        }
        d.deserialize_any(ArrayVisitor(std::marker::PhantomData))
    }
}

// Value と同じく、重なった最上位の欄は最後の値を採る。使わない欄は木を作らない。
macro_rules! fields {
    ($name:ident { $($field:ident : $ty:ty => $key:literal),* $(,)? }) => {
        /// 報告のうち名前と型が分かった欄だけを保持する。
        #[derive(Default)]
        pub(in crate::benitoite) struct $name { $(pub $field:$ty),* }
        impl Fields for $name {
            fn field<'de,A:MapAccess<'de>>(&mut self,key:&str,map:&mut A)->Result<(),A::Error>{
                match key { $($key=>self.$field=map.next_value()?,)* _=>{let _ignored=map.next_value::<IgnoredAny>()?;} } Ok(())
            }
        }
    }
}
fields!(Header {
    schema:Scalar => "schemaVersion",
    kind:Scalar => "kind",
    status:Scalar => "status",
});
fields!(Success {
    complete:Scalar => "complete",
    executed:Scalar => "executed",
    aggregate:Object<Aggregate>  => "aggregateEffects",
    targets:Array<Targets>  => "targets",
    sources:Array<Sources>  => "sources",
    limits:Presence<LimitsValue> => "limits",
});
fields!(Aggregate {
    basis:Scalar => "basis",
    expanded:Array<Effects>  => "expanded",
    bounds:Array<Bounds> => "bounds",
});
fields!(Target {
    main:Object<Contract>  => "main",
    shell:Scalar => "processShellReference",
    entry_form:Option<Scalar> => "entryForm",
    limits:Presence<LimitsValue> => "limits",
});
fields!(Contract {
    shell:Scalar => "processShellReference",
});
fields!(Source {
    kind:Scalar => "kind",
    path:Scalar => "displayPath",
    hash:Object<Hash>  => "contentHash",
});
fields!(Hash {
    algorithm:Scalar => "algorithm",
    value:Scalar => "value",
});
fields!(Check {
    diagnostics:Option<Vec<Diagnostic>>  => "diagnostics",
});
fields!(Usage {
    diagnostics:Array<Messages>  => "diagnostics",
});
fields!(Message {
    message:Scalar => "message",
});
fields!(LimitsValue {
    max_call_stack:Presence<LimitValue> => "maxCallStack",
    wasm_memory:Presence<LimitValue> => "wasmMemory",
    wasm_fuel:Presence<LimitValue> => "wasmFuel",
    wasm_transfer:Presence<LimitValue> => "wasmTransfer",
});
fields!(LimitValue {
    value:Scalar => "value",
    bytes:Scalar => "bytes",
    source:Scalar => "source",
});
fields!(Bound {
    name:Scalar => "name",
    scope:ScopeValue => "scope",
});
fields!(HostValue {
    kind:Scalar => "kind",
    name:Scalar => "name",
    family:Scalar => "family",
    address:Scalar => "address",
    prefix_length:Scalar => "prefixLength",
});
fields!(PortsValue {
    minimum:Scalar => "minimum",
    maximum:Scalar => "maximum",
});

#[derive(Default)]
/// 展開したエフェクトの集合と、知らない名前・型があった印。
pub(in crate::benitoite) struct Effects {
    pub values: BTreeSet<Effect>,
    pub invalid: bool,
}
impl Fold for Effects {
    type Item = Scalar;
    fn push(&mut self, value: Scalar) {
        if let Some(effect) = value.string().and_then(Effect::from_name) {
            self.values.insert(effect);
        } else {
            self.invalid = true;
        }
    }
}
/// 報告の Target の入口の形の欄を、照合するときだけ判定できる形で保持する。
#[derive(Clone, Copy, Debug)]
pub(in crate::benitoite) enum FormField {
    /// 欄が無い、または `null`。ハーネスが渡した形を使う。
    Absent,
    /// 知っている綴りの入口の形。
    Known(super::EntryForm),
    /// 知らない綴り、または文字列でない値。
    Invalid,
}

#[derive(Default)]
/// run と test のそれぞれの位置で見つかったシェル参照と、対象ごとの上限と入口の形。
pub(in crate::benitoite) struct Targets {
    pub run: bool,
    pub test: bool,
    pub limits: Vec<Presence<LimitsValue>>,
    pub entry_forms: Vec<FormField>,
}
impl Fold for Targets {
    type Item = Object<Target>;
    fn push(&mut self, value: Self::Item) {
        if let Some(value) = value.0 {
            self.test |= value.shell.string() == Some("present");
            self.run |= value
                .main
                .0
                .is_some_and(|main| main.shell.string() == Some("present"));
            self.limits.push(value.limits);
            let form = match value.entry_form {
                None => FormField::Absent,
                Some(scalar) => scalar
                    .string()
                    .and_then(super::EntryForm::from_report)
                    .map_or(FormField::Invalid, FormField::Known),
            };
            self.entry_forms.push(form);
        }
    }
}
#[derive(Default)]
/// 確認に使う利用者のソースと、不正な欄があった印。
pub(in crate::benitoite) struct Sources {
    pub values: Vec<ApprovalSource>,
    pub invalid: bool,
}
impl Fold for Sources {
    type Item = Object<Source>;
    fn push(&mut self, value: Self::Item) {
        let Some(source) = value.0 else {
            return;
        };
        if source.kind.string() != Some("user") {
            return;
        }
        if let Some((path, (algorithm, value))) = source.path.string().zip(
            source
                .hash
                .0
                .as_ref()
                .and_then(|h| h.algorithm.string().zip(h.value.string())),
        ) {
            self.values.push(ApprovalSource {
                display_path: path.into(),
                content_hash: ContentHash {
                    algorithm: algorithm.into(),
                    value: value.into(),
                },
            });
        } else {
            self.invalid = true;
        }
    }
}
#[derive(Default)]
/// 使い方の誤りで表示する、最初の診断の文だけを保持する。
pub(in crate::benitoite) struct Messages {
    seen: bool,
    pub first: Option<String>,
}
impl Fold for Messages {
    type Item = Object<Message>;
    fn push(&mut self, value: Self::Item) {
        if !self.seen {
            self.seen = true;
            self.first = value.0.and_then(|v| v.message.string().map(str::to_owned));
        }
    }
}

/// 欄そのものが無いことと、欄があって `null` であることを区別して保持する。
pub(in crate::benitoite) struct Presence<T>(pub Option<T>, pub bool);
impl<T> Default for Presence<T> {
    fn default() -> Self {
        Self(None, false)
    }
}
impl<'de, T: Fields> Deserialize<'de> for Presence<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct PresenceVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Fields> Visitor<'de> for PresenceVisitor<T> {
            type Value = Presence<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(text::REPORT_JSON)
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(Presence(None, true))
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(Presence(None, true))
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(Presence(None, true))
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(Presence(None, true))
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(Presence(None, true))
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(Presence(None, true))
            }
            fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
                Ok(Presence(None, true))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
                skip_seq(a)?;
                Ok(Presence(None, true))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut value = T::default();
                while let Some(key) = map.next_key::<String>()? {
                    value.field(&key, &mut map)?;
                }
                Ok(Presence(Some(value), true))
            }
        }
        d.deserialize_any(PresenceVisitor(std::marker::PhantomData))
    }
}

/// 範囲のうち、壊れた値を全対象に倒した後の `scope`。
#[derive(Default)]
pub(in crate::benitoite) struct ScopeValue(pub Scope);
impl<'de> Deserialize<'de> for ScopeValue {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ScopeVisitor;
        impl<'de> Visitor<'de> for ScopeVisitor {
            type Value = ScopeValue;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(text::REPORT_JSON)
            }
            ignore_scalars!();
            fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<Self::Value, A::Error> {
                skip_seq(a)?;
                Ok(ScopeValue(Scope::All))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut kind = Scalar::Other;
                let mut path = Scalar::Other;
                let mut host = Object::<HostValue>::default();
                let mut ports = Object::<PortsValue>::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "kind" => kind = map.next_value()?,
                        "path" => path = map.next_value()?,
                        "host" => host = map.next_value()?,
                        "ports" => ports = map.next_value()?,
                        _ => {
                            let _ignored = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(ScopeValue(scope_value(
                    kind.string(),
                    &path,
                    host.0,
                    ports.0,
                )))
            }
        }
        d.deserialize_any(ScopeVisitor)
    }
}

fn scope_value(
    kind: Option<&str>,
    path: &Scalar,
    host: Option<HostValue>,
    ports: Option<PortsValue>,
) -> Scope {
    match kind {
        Some("all") => Scope::All,
        Some("pathExact") => path
            .string()
            .map_or(Scope::All, |path| bounds::path_scope(PathKind::Exact, path)),
        Some("pathTree") => path
            .string()
            .map_or(Scope::All, |path| bounds::path_scope(PathKind::Tree, path)),
        Some("endpoint") => {
            let (Some(host), Some(ports)) = (
                host.and_then(|host| host.host()),
                ports.and_then(|ports| ports.ports()),
            ) else {
                return Scope::All;
            };
            Scope::Endpoint { host, ports }
        }
        _ => Scope::All,
    }
}

impl HostValue {
    fn host(&self) -> Option<Host> {
        let kind = self.kind.string()?;
        if let Some(name) = self.name.string() {
            let kind = match kind {
                "exact" => HostNameKind::Exact,
                "one" => HostNameKind::One,
                "many" => HostNameKind::Many,
                _ => return None,
            };
            return bounds::name_host(kind, name);
        }
        let family = match self.family.string()? {
            "v4" => Family::V4,
            "v6" => Family::V6,
            _ => return None,
        };
        let address = self.address.string()?;
        let kind = match kind {
            "exact" => HostIpKind::Exact,
            "cidr" => HostIpKind::Cidr,
            _ => return None,
        };
        bounds::ip_host(kind, family, address, self.prefix_length.unsigned())
    }
}

impl PortsValue {
    fn ports(&self) -> Option<Ports> {
        Ports::new(self.minimum.unsigned()?, self.maximum.unsigned()?)
    }
}

/// 報告の `bounds` を逐次読み、読めない原子を印だけ残す。
#[derive(Default)]
pub(in crate::benitoite) struct Bounds {
    pub atoms: Vec<(Scalar, Scope)>,
    pub overflow: bool,
    pub malformed: bool,
    count: usize,
}
impl Fold for Bounds {
    type Item = Object<Bound>;
    fn push(&mut self, value: Self::Item) {
        self.count = self.count.saturating_add(1);
        if self.count > bounds::MAX_REPORT_ATOMS {
            self.overflow = true;
            self.atoms.clear();
            return;
        }
        match value.0 {
            Some(bound) => self.atoms.push((bound.name, bound.scope.0)),
            None => self.malformed = true,
        }
    }
}
