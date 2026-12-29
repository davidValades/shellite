//! Read Windows counters and optional CPU telemetry on the sensor worker.
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::{Foundation::LUID, System::Performance::*};

#[derive(Default, Debug)]
pub struct Reading {
    pub gpu: Option<f32>,
    pub cpu_temperature: Option<f32>,
    /// Degrees Celsius divided by 100 for the graph.
    pub gpu_temperature: Option<f32>,
}
#[derive(Default)]
pub struct Sensors {
    adapters: Vec<Adapter>,
    refresh: Option<Instant>,
    thermal: Option<Thermal>,
    checked: bool,
}
struct Adapter {
    handle: u32,
    luid: LUID,
    last: Vec<Option<i64>>,
    at: Option<Instant>,
}
fn statistics(luid: LUID, node: Option<u32>) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut q = D3DKMT_QUERYSTATISTICS { Type: D3DKMT_QUERYSTATISTICS_ADAPTER, AdapterLuid: luid, ..Default::default() };
    if let Some(id) = node {
        q.Type = D3DKMT_QUERYSTATISTICS_NODE;
        q.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: id };
    }
    // The driver writes QueryResult despite the const declaration in the SDK.
    unsafe { D3DKMTQueryStatistics(&raw mut q).ok().ok()? };
    Some(q.QueryResult)
}
fn load(prev: i64, now: i64, time: Duration) -> Option<f32> {
    if time.is_zero() || time > Duration::from_secs(10) || prev < 0 || now < prev {
        return None;
    }
    Some(((now - prev) as f64 / (time.as_secs_f64() * 10_000_000.)).min(1.) as f32)
}
fn temperature(handle: u32) -> Option<f32> {
    let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
    let mut info =
        D3DKMT_QUERYADAPTERINFO { hAdapter: handle, Type: KMTQAITYPE_ADAPTERPERFDATA, pPrivateDriverData: (&raw mut perf).cast(), PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32 };
    unsafe { D3DKMTQueryAdapterInfo(&mut info).ok().ok()? }
    (1..=1500).contains(&perf.Temperature).then_some(perf.Temperature as f32 / 1000.)
}

impl Drop for Adapter {
    fn drop(&mut self) {
        unsafe {
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.handle });
        }
    }
}

// Only accept firmware zone IDs explicitly identifying a CPU. TZ01, for
// example, may be the chassis, a battery, or a fixed placeholder.
fn cpu_zone(name: &str) -> bool {
    let id = name.rsplit(['.', '\\']).next().unwrap_or("").to_ascii_uppercase();
    id.strip_prefix("CPU").is_some_and(|tail| tail.bytes().all(|b| b.is_ascii_digit()))
}
struct Thermal {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}
impl Drop for Thermal {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Thermal {
    fn open() -> Option<Self> {
        let mut q = PDH_HQUERY::default();
        unsafe {
            if PdhOpenQueryW(None, 0, &mut q) != 0 {
                return None;
            }
            let mut t = Self { query: q, counter: PDH_HCOUNTER::default() };
            if PdhAddEnglishCounterW(q, w!(r"\Thermal Zone Information(*)\Temperature"), 0, &mut t.counter) != 0 {
                return None;
            }
            Some(t)
        }
    }
    fn read(&self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            // The string data follows the items in the same aligned buffer.
            let mut items = [PDH_FMT_COUNTERVALUE_ITEM_W::default(); 128];
            let mut size = size_of_val(&items) as u32;
            let mut count = 0;
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items.as_mut_ptr())) != 0 {
                return None;
            }
            let mut peak = None;
            for item in items.get(..count as usize)? {
                if item.FmtValue.CStatus > 1 || item.szName.is_null() || !cpu_zone(&item.szName.to_string().ok()?) {
                    continue;
                }
                let temp = (item.FmtValue.Anonymous.doubleValue - 273.15) as f32;
                if (1.0..150.0).contains(&temp) {
                    peak = Some(temp.max(peak.unwrap_or_default()))
                }
            }
            peak.map(|c| c / 100.)
        }
    }
}
impl Sensors {
    pub fn active(&self) -> bool {
        !self.adapters.is_empty()
    }
    pub fn release(&mut self) {
        self.adapters.clear();
        self.refresh = None;
    }
    fn discover(&mut self, now: Instant) {
        let old = std::mem::take(&mut self.adapters);
        self.refresh = Some(now + Duration::from_secs(60));
        let mut list = [D3DKMT_ADAPTERINFO::default(); 16];
        let mut args = D3DKMT_ENUMADAPTERS2 { NumAdapters: list.len() as u32, pAdapters: list.as_mut_ptr() };
        if unsafe { D3DKMTEnumAdapters2(&mut args) }.is_err() {
            return;
        }
        for d in list.iter().take(args.NumAdapters as usize) {
            let mut a = Adapter { handle: d.hAdapter, luid: d.AdapterLuid, last: Vec::new(), at: None };
            let Some(result) = statistics(a.luid, None) else { continue };
            let count = unsafe { result.AdapterInformation.NodeCount };
            if !(1..=128).contains(&count) {
                continue;
            }
            if let Some(previous) = old.iter().find(|p| p.luid == a.luid) {
                a.at = previous.at;
                a.last.clone_from(&previous.last)
            }
            a.last.resize(count as usize, None);
            self.adapters.push(a);
        }
    }
    pub fn sample(&mut self, cpu: bool, gpu: bool, heat: bool) -> Reading {
        let mut out = Reading::default();
        if cpu {
            out.cpu_temperature = crate::thermal_service::sample().map(|t| t / 100.);
        }
        if cpu && out.cpu_temperature.is_none() {
            if !self.checked {
                self.checked = true;
                self.thermal = Thermal::open();
            }
            out.cpu_temperature = self.thermal.as_ref().and_then(Thermal::read);
            if out.cpu_temperature.is_none() {
                self.thermal = None
            }
        }
        if !gpu && !heat {
            self.adapters.clear();
            self.refresh = None;
            return out;
        }
        let now = Instant::now();
        if self.refresh.is_none_or(|t| t <= now) {
            self.discover(now)
        }
        for a in &mut self.adapters {
            if heat {
                if let Some(t) = temperature(a.handle) {
                    out.gpu_temperature = Some(t.max(out.gpu_temperature.unwrap_or_default()));
                }
            }
            if !gpu {
                a.at = None;
                continue;
            }
            let dt = a.at.replace(now).map(|t| now.duration_since(t));
            for (idx, prev) in a.last.iter_mut().enumerate() {
                let current = statistics(a.luid, Some(idx as u32)).map(|r| unsafe { r.NodeInformation.GlobalInformation.RunningTime });
                if let (Some(p), Some(v), Some(elapsed)) = (*prev, current, dt) {
                    if let Some(busy) = load(p, v, elapsed) {
                        out.gpu = Some(busy.max(out.gpu.unwrap_or_default()))
                    }
                }
                *prev = current;
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zone_must_refer_to_cpu() {
        assert!(cpu_zone(r"\_TZ.CPU0"));
        assert!(!cpu_zone(r"\_TZ.TZ01"));
        assert!(!cpu_zone("GPU"));
        assert!(!cpu_zone("CPUF"));
    }
    #[test]
    fn node_counters_ignore_resets_and_pauses() {
        let sec = Duration::from_secs(1);
        assert_eq!(load(10, 2_500_010, sec), Some(0.25));
        assert_eq!(load(10, 10, sec), Some(0.));
        assert_eq!(load(10, 0, sec), None);
        assert_eq!(load(0, 100, Duration::from_secs(30)), None);
        assert_eq!(load(0, 20_000_000, sec), Some(1.));
    }
}
