//! Local read-only WMI access. Queries are assembled only from static schema
//! strings. User-supplied names are matched in Rust after enumeration.
use serde_json::{Value, json};
use std::{
    marker::PhantomData,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::System::{
        Com::*,
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::*,
        Wmi::*,
    },
    core::{BSTR, HSTRING, PCWSTR},
};
pub const CIMV2: &str = r"ROOT\CIMV2";
type Result<T> = std::result::Result<T, String>;

fn diagnostic(scope: &str, error: windows::core::Error) -> String {
    let help = match error.code().0 as u32 {
        0x80041003 | 0x80070005 => "Bu bilgiye erişim izni yok. Yönetici izni gerekebilir.",
        0x8004100e | 0x80041010 => "Bu sistemde ilgili WMI sağlayıcısı bulunamadı.",
        _ => return format!("{scope} • {error}"),
    };
    format!("{help} • {scope} • {error}")
}

pub(crate) struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    pub fn enter() -> Result<Self> {
        // SAFETY: each successful initialization owns one matching uninitialization.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|e| e.to_string())?;
        Ok(Self(PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: never sent across threads; initialized once, including S_FALSE.
        unsafe { CoUninitialize() }
    }
}
pub struct Session {
    pub(crate) service: IWbemServices,
    // Fields drop in declaration order. Release COM interfaces first.
    _guard: Apartment,
}
fn value(v: &VARIANT, kind: i32) -> Option<Value> {
    match v.vt() {
        VT_EMPTY | VT_NULL => Some(Value::Null),
        vt if vt == (VT_ARRAY | VT_I4) => {
            let mut values = [0i32; 128];
            let mut len = 0;
            // SAFETY: the VARIANT owns a signed 32-bit array. The conversion
            // checks its size against the supplied slice length.
            unsafe { VariantToInt32Array(v, &mut values, &mut len) }.ok()?;
            Some(json!(values.get(..len as usize)?))
        }
        VT_BSTR => {
            let s = BSTR::try_from(v).ok()?.to_string();
            if kind == CIM_UINT64.0 {
                return s.parse::<u64>().ok().map(Value::from);
            }
            if kind == CIM_SINT64.0 {
                return s.parse::<i64>().ok().map(Value::from);
            }
            Some(Value::String(s))
        }
        VT_BOOL => bool::try_from(v).ok().map(Value::from),
        VT_R4 | VT_R8 => f64::try_from(v)
            .ok()
            .filter(|n| n.is_finite())
            .map(Value::from),
        VT_I4 if kind == CIM_UINT32.0 => i32::try_from(v).ok().map(|n| Value::from(n as u32)),
        VT_I1 | VT_I2 | VT_I4 | VT_I8 | VT_INT => i64::try_from(v).ok().map(Value::from),
        VT_UI1 | VT_UI2 | VT_UI4 | VT_UI8 | VT_UINT => u64::try_from(v).ok().map(Value::from),
        _ => None,
    }
}
impl Session {
    pub fn open(namespace: &'static str) -> Result<Self> {
        // SAFETY: all calls are local, synchronous and use the caller's token.
        // Owned strings and COM wrappers bound all parameter lifetimes.
        unsafe {
            let guard = Apartment::enter()?;
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
            let empty = BSTR::new();
            let service = locator
                .ConnectServer(
                    &BSTR::from(namespace),
                    &empty,
                    &empty,
                    &empty,
                    WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                    &empty,
                    None,
                )
                .map_err(|e| diagnostic(namespace, e))?;
            CoSetProxyBlanket(
                &service,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| e.to_string())?;
            Ok(Self {
                service,
                _guard: guard,
            })
        }
    }
    pub fn rows(
        &self,
        class: &'static str,
        columns: &[&'static str],
        condition: &'static str,
    ) -> Result<Vec<Value>> {
        let query = format!("SELECT {} FROM {class} {condition}", columns.join(","));
        let names: Vec<_> = columns.iter().map(|&s| HSTRING::from(s)).collect();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut rows = Vec::new();
        // SAFETY: COM is active for self's lifetime. All interface references,
        // VARIANTs and batches are released before the session is dropped.
        unsafe {
            let cursor = self
                .service
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(query.as_str()),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| diagnostic(class, e))?;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(format!("{class} zaman aşımına uğradı."));
                }
                let mut batch: [Option<IWbemClassObject>; 32] = std::array::from_fn(|_| None);
                let mut count = 0;
                let status = cursor.Next(
                    remaining.as_millis().clamp(1, 1000) as i32,
                    &mut batch,
                    &mut count,
                );
                status.ok().map_err(|e| diagnostic(class, e))?;
                if rows.len() + count as usize > 65536 {
                    return Err(format!("{class} kayıt sınırını aştı."));
                }
                for row in batch.into_iter().take(count as usize).flatten() {
                    let mut entry = json!({});
                    for (key, name) in columns.iter().zip(&names) {
                        let mut v = VARIANT::default();
                        let mut kind = 0;
                        row.Get(PCWSTR(name.as_ptr()), 0, &mut v, Some(&mut kind), None)
                            .map_err(|e| format!("{class}.{key} • {e}"))?;
                        entry[*key] = value(&v, kind)
                            .ok_or_else(|| format!("Desteklenmeyen veri türü • {class}.{key}"))?;
                    }
                    rows.push(entry);
                }
                if status.0 != WBEM_S_TIMEDOUT.0 && count < 32 {
                    break;
                }
            }
        }
        Ok(rows)
    }
}
pub fn query(class: &'static str, fields: &[&'static str]) -> Result<Vec<Value>> {
    Session::open(CIMV2)?.rows(class, fields, "")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_numeric_looking_text_and_unsigned_ranges() {
        let s = VARIANT::from(BSTR::from("18446744073709551615"));
        assert_eq!(value(&s, CIM_UINT64.0), Some(json!(u64::MAX)));
        assert_eq!(value(&s, CIM_STRING.0), Some(json!("18446744073709551615")));
        assert_eq!(
            value(&VARIANT::from(-1i32), CIM_UINT32.0),
            Some(json!(u32::MAX))
        );
        assert_eq!(value(&VARIANT::default(), 0), Some(Value::Null));
    }
    #[test]
    fn local_queries_release_thread_and_recover_after_missing_provider() {
        assert!(Session::open(r"ROOT\WinOptMissingProvider").is_err());
        for _ in 0..2 {
            let result = query(
                "Win32_OperatingSystem",
                &["Caption", "TotalVisibleMemorySize"],
            )
            .unwrap();
            assert!(result[0]["Caption"].is_string());
            assert!(
                result[0]["TotalVisibleMemorySize"]
                    .as_u64()
                    .is_some_and(|n| n > 0)
            );
        }
    }
}
