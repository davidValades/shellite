//! Optional sensor provider. Never treat a generic ACPI zone as the CPU.
use std::time::{Duration, Instant};
use windows::{
    core::{w, BSTR, PCWSTR},
    Win32::System::{Com::*, Variant::VARIANT, Wmi::*},
};
#[derive(Default)]
pub struct Sensors {
    service: Option<IWbemServices>,
    retry: Option<Instant>,
}
fn connect() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let e = BSTR::new();
        locator.ConnectServer(&BSTR::from(r"ROOT\LibreHardwareMonitor"), &e, &e, &e, 0, &e, None).ok()
    }
}
fn field(row: &IWbemClassObject, key: PCWSTR) -> Option<VARIANT> {
    let mut v = VARIANT::default();
    unsafe { row.Get(key, 0, &mut v, None, None).ok()? };
    Some(v)
}
fn query(s: &IWbemServices) -> Option<(Option<f32>, Option<f32>)> {
    let rows = unsafe {
        s.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT Name, Value FROM Sensor WHERE (SensorType='Temperature' AND Name='CPU Package') OR (SensorType='Load' AND Name='GPU Core')"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
        .ok()?
    };
    let (mut cpu, mut gpu) = (None, None);
    for _ in 0..16 {
        let mut row = [None];
        let mut count = 0;
        unsafe { rows.Next(80, &mut row, &mut count).ok().ok()? };
        let Some(r) = row[0].as_ref() else { break };
        let Some(value) = field(r, w!("Value")).and_then(|v| f64::try_from(&v).ok()) else { continue };
        let name = BSTR::try_from(&field(r, w!("Name"))?).ok()?.to_string();
        let v = value as f32 / 100.0;
        match name.as_str() {
            "CPU Package" if v > 0.0 && v < 1.5 => cpu = Some(v),
            "GPU Core" if (0.0..=1.0).contains(&v) => gpu = Some(gpu.map_or(v, |old: f32| old.max(v))),
            _ => {}
        }
    }
    Some((cpu, gpu))
}
impl Sensors {
    pub fn sample(&mut self) -> (Option<f32>, Option<f32>) {
        if self.retry.is_some_and(|t| Instant::now() < t) {
            return (None, None);
        }
        if self.service.is_none() {
            self.service = connect()
        }
        if let Some(pair) = self.service.as_ref().and_then(query) {
            return pair;
        }
        self.service = None;
        self.retry = Some(Instant::now() + Duration::from_secs(300));
        (None, None)
    }
}
