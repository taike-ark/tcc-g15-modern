//! The real AWCC channel over native WMI COM.
//!
//! Differences from the C# implementation (documented in the migration notes):
//! * native `IWbemServices`/`IWbemClassObject` instead of late-bound IDispatch;
//! * the parameter name is discovered once per method from the method
//!   signature, with the same candidate fallbacks;
//! * the COM apartment is owned by the hardware thread, so no gate lock is
//!   needed around calls.

use tccg15_core::devices::AwccChannel;
use tccg15_core::protocol::AwccMethod;
use tccg15_win::com::{ComApartment, Com};
use tccg15_win::types::{COINIT_MULTITHREADED, HRESULT, succeeded};
use tccg15_win::wmi::{Bstr, IWbemClassObject, WmiConnection, WmiValue};

pub const WMI_NAMESPACE: &str = r"root\WMI";
pub const WMI_CLASS: &str = "AWCCWmiMethodFunction";
const IN_PARAM_CANDIDATES: [&str; 4] = ["arg2", "arg", "Arg0", "Argument"];
const OUT_VALUE_CANDIDATES: [&str; 3] = ["argr", "arg1", "ReturnValue"];

fn trace(message: &str) {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("TCCG15_WMI_TRACE").is_some()) {
        return;
    }
    use std::io::Write;
    let path = std::env::temp_dir().join("tccg15-wmi.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

struct MethodBinding {
    method: AwccMethod,
    in_sig: Com<IWbemClassObject>,
    discovered_name: Option<String>,
}

pub struct WmiChannel {
    // Field order matters: COM interface pointers must be released before
    // CoUninitialize runs (fields drop in declaration order).
    bindings: Vec<MethodBinding>,
    connection: WmiConnection,
    instance_path: String,
    last_error: Option<String>,
    _apartment: ComApartment,
}

impl WmiChannel {
    /// Open the WMI channel. Must be called on the thread that will use it.
    pub fn open() -> Result<Self, String> {
        trace("channel: open start");
        let apartment = ComApartment::init(COINIT_MULTITHREADED);
        if !apartment.is_ok() {
            return Err("COM 初始化失败。".to_string());
        }
        let connection = WmiConnection::connect(WMI_NAMESPACE)?;
        trace("channel: connected");
        let (instance, instance_path) = connection.query_first_instance(WMI_CLASS)?;
        trace("channel: instance acquired");

        let mut bindings = Vec::with_capacity(3);
        for method in [
            AwccMethod::ThermalInformation,
            AwccMethod::FanSensors,
            AwccMethod::ThermalControl,
        ] {
            let name = method.wmi_name();
            trace(&format!("channel: binding {name}"));
            let signature = instance
                .get_method(name)
                .or_else(|| {
                    // Some providers only expose method signatures on the class.
                    connection
                        .get_object(WMI_CLASS)
                        .ok()
                        .and_then(|class| class.get_method(name))
                });
            let Some((in_sig, _out_sig)) = signature else {
                return Err(format!("WMI 方法 {name} 没有签名。"));
            };
            let discovered = in_sig.property_names().into_iter().find(|n| !n.is_empty());
            for (param, ty) in in_sig.property_types() {
                trace(&format!("channel: param {param} cimtype={ty}"));
            }
            trace(&format!(
                "channel: binding {name} param={:?}",
                discovered.as_deref()
            ));
            bindings.push(MethodBinding {
                method,
                in_sig,
                discovered_name: discovered,
            });
        }

        Ok(Self {
            _apartment: apartment,
            connection,
            instance_path,
            bindings,
            last_error: None,
        })
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Diagnostic helper: discovered in-parameter name for a method.
    pub fn in_parameter_name(&self, method: AwccMethod) -> Option<String> {
        self.bindings
            .iter()
            .find(|b| b.method == method)
            .and_then(|b| b.discovered_name.clone())
    }

    fn invoke_inner(&mut self, method: AwccMethod, arg: u32) -> Result<u32, String> {
        trace(&format!("invoke: {} arg={arg:#X}", method.wmi_name()));
        let candidates: Vec<String> = {
            let binding = self
                .bindings
                .iter()
                .find(|b| b.method == method)
                .ok_or_else(|| format!("方法 {} 未绑定", method.wmi_name()))?;
            let mut list = Vec::with_capacity(4);
            if let Some(name) = &binding.discovered_name {
                list.push(name.clone());
            }
            for name in IN_PARAM_CANDIDATES {
                if !list.iter().any(|n| n == name) {
                    list.push(name.to_string());
                }
            }
            list
        };

        let mut last_error = None;
        for candidate in candidates {
            let result: Result<u32, String> = {
                let binding = self
                    .bindings
                    .iter()
                    .find(|b| b.method == method)
                    .expect("binding");
                let Some(in_params) = binding.in_sig.spawn_instance() else {
                    trace("invoke: spawn_instance null");
                    last_error = Some("SpawnInstance 失败".to_string());
                    continue;
                };
                trace("invoke: spawn_instance ok");
                if !in_params.put_u32(&candidate, arg) {
                    trace(&format!("invoke: put {candidate} failed"));
                    last_error = Some(format!("入参 {candidate} 不存在"));
                    continue;
                }
                trace(&format!("invoke: put {candidate} ok"));
                match self
                    .connection
                    .services()
                    .exec_method(&self.instance_path, method.wmi_name(), &in_params)
                {
                    Ok(out) => {
                        trace("invoke: exec_method ok");
                        match read_out_value(&out) {
                        Some(raw) => Ok(raw),
                        None => {
                            trace("invoke: out unreadable");
                            last_error = Some(format!(
                                "{}({}) 出参无法解析(ReturnValue/argr)。",
                                method.wmi_name(),
                                candidate
                            ));
                            continue;
                        }
                    }},
                    Err(e) => {
                        trace(&format!("invoke: exec_method failed: {e}"));
                        last_error = Some(e);
                        continue;
                    }
                }
            };
            match result {
                Ok(raw) => {
                    self.last_error = None;
                    return Ok(raw);
                }
                Err(e) => {
                    last_error = Some(e);
                }
            }
        }
        self.last_error = last_error.clone();
        Err(last_error.unwrap_or_else(|| format!("{} 调用失败", method.wmi_name())))
    }
}

impl AwccChannel for WmiChannel {
    fn invoke(&mut self, method: AwccMethod, arg: u32) -> Result<u32, String> {
        self.invoke_inner(method, arg)
    }
}

/// Read the numeric out value: `argr` -> `arg1` -> `ReturnValue` (bool skipped),
/// then enumerate every out property and take the first non-bool integer.
fn read_out_value(out: &Com<IWbemClassObject>) -> Option<u32> {
    for name in OUT_VALUE_CANDIDATES {
        if let Some(value) = out.get(name) {
            if let WmiValue::Bool(_) = value {
                continue;
            }
            if let Some(raw) = value.as_u32() {
                return Some(raw);
            }
        }
    }
    for name in out.property_names() {
        let Some(value) = out.get(&name) else {
            continue;
        };
        if let WmiValue::Bool(_) = value {
            continue;
        }
        if let Some(raw) = value.as_u32() {
            return Some(raw);
        }
    }
    None
}

pub struct UnavailableChannel {
    reason: String,
}

impl UnavailableChannel {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl AwccChannel for UnavailableChannel {
    fn invoke(&mut self, _method: AwccMethod, _arg: u32) -> Result<u32, String> {
        Err(self.reason.clone())
    }
    fn is_open(&self) -> bool {
        false
    }
}

/// Forward a borrowed channel so a probe can keep ownership for latency tests.
pub struct RefChannel<'a>(pub &'a mut dyn AwccChannel);

impl AwccChannel for RefChannel<'_> {
    fn invoke(&mut self, method: AwccMethod, arg: u32) -> Result<u32, String> {
        self.0.invoke(method, arg)
    }
}

#[allow(dead_code)]
fn _hresult_ok(hr: HRESULT) -> bool {
    succeeded(hr)
}

#[allow(dead_code)]
fn _bstr(s: &str) -> Bstr {
    Bstr::from_str(s)
}
