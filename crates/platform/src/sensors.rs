//! Read Windows counters and optional CPU telemetry on the sensor worker.
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::{Foundation::LUID, System::Performance::*};

const DORMANT: u8 = 3;

#[derive(Default, Debug)]
pub struct Reading {
    pub gpu: Option<f32>,
    /// No new point this tick. Preserve the graph instead of inventing a sample.
    pub gpu_deferred: bool,
    pub cpu_temperature: Option<f32>,
    /// Degrees Celsius divided by 100 for the graph.
    pub gpu_temperature: Option<f32>,
}
#[derive(Default)]
pub struct Sensors {
    adapters: Vec<Adapter>,
    refresh: Option<Instant>,
    gpu_due: Option<Instant>,
    thermal: Option<Thermal>,
    checked: bool,
}
#[derive(Clone, Copy, Default)]
struct Node {
    last: Option<(i64, Instant)>,
    idle: u8,
}
struct Adapter {
    handle: u32,
    luid: LUID,
    nodes: Vec<Node>,
    primary: usize,
    probe: usize,
    seeded: bool,
}
fn hardware_adapter(handle: u32) -> bool {
    let mut flags = 0u32;
    let mut info = D3DKMT_QUERYADAPTERINFO { hAdapter: handle, Type: KMTQAITYPE_ADAPTERTYPE, pPrivateDriverData: (&raw mut flags).cast(), PrivateDriverDataSize: size_of::<u32>() as u32 };
    // D3DKMT_ADAPTERTYPE: bit 0 = RenderSupported, bit 2 = SoftwareDevice.
    unsafe { D3DKMTQueryAdapterInfo(&mut info).ok().is_err() || (flags & 1 != 0 && flags & 4 == 0) }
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

fn nodes_to_poll(nodes: &[Node], primary: usize, probe: &mut usize, max_dormant: usize) -> Vec<usize> {
    let len = nodes.len();
    if len == 0 {
        return Vec::new();
    }
    let mut indices = Vec::with_capacity(len);
    for (idx, node) in nodes.iter().enumerate() {
        if idx == primary || node.idle < DORMANT {
            indices.push(idx);
        }
    }
    let mut checked = 0;
    let mut added = 0;
    let mut cursor = *probe % len;
    while checked < len && added < max_dormant {
        let idx = cursor;
        cursor = (cursor + 1) % len;
        checked += 1;
        if idx != primary && nodes[idx].idle >= DORMANT {
            indices.push(idx);
            added += 1;
        }
    }
    *probe = cursor;
    indices
}

fn update_node(node: &mut Node, primary: &mut usize, idx: usize, current: Option<i64>, now: Instant) -> Option<f32> {
    let prev = node.last;
    node.last = current.map(|v| (v, now));
    let (Some((p, at)), Some(v)) = (prev, current) else { return None };
    if v > p {
        node.idle = 0;
        *primary = idx;
    } else {
        node.idle = node.idle.saturating_add(1).min(DORMANT);
    }
    load(p, v, now.duration_since(at))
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
        self.gpu_due = None;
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
            let mut a = Adapter { handle: d.hAdapter, luid: d.AdapterLuid, nodes: Vec::new(), primary: 0, probe: 0, seeded: false };
            if !hardware_adapter(a.handle) {
                continue;
            }
            let Some(result) = statistics(a.luid, None) else { continue };
            let count = unsafe { result.AdapterInformation.NodeCount };
            if !(1..=128).contains(&count) {
                continue;
            }
            if let Some(previous) = old.iter().find(|p| p.luid == a.luid) {
                a.nodes.clone_from(&previous.nodes);
                a.primary = previous.primary.min(count as usize - 1);
                a.probe = previous.probe % count as usize;
                a.seeded = previous.seeded && previous.nodes.len() == count as usize;
            }
            a.nodes.resize(count as usize, Node::default());
            self.adapters.push(a);
        }
    }
    pub fn sample(&mut self, cpu: bool, gpu: bool, heat: bool) -> Reading {
        self.sample_visible(cpu, gpu, heat, true)
    }

    pub fn sample_visible(&mut self, cpu: bool, gpu: bool, heat: bool, gpu_panel: bool) -> Reading {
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
            self.release();
            return out;
        }
        let now = Instant::now();
        if !gpu {
            self.gpu_due = None;
        }
        out.gpu_deferred = !gpu_panel && self.gpu_due.is_some_and(|due| now < due);
        if out.gpu_deferred && !heat {
            return out;
        }
        if self.refresh.is_none_or(|t| t <= now) {
            self.discover(now)
        }
        let dormant_probes = if gpu_panel { 2 } else { 1 };
        for a in &mut self.adapters {
            if heat {
                if let Some(t) = temperature(a.handle) {
                    out.gpu_temperature = Some(t.max(out.gpu_temperature.unwrap_or_default()));
                }
            }
            if !gpu {
                a.seeded = false;
                for n in &mut a.nodes {
                    n.last = None;
                }
                continue;
            }
            if out.gpu_deferred {
                continue;
            }
            if !a.seeded {
                let mut first_active = None;
                for (idx, node) in a.nodes.iter_mut().enumerate() {
                    let current = statistics(a.luid, Some(idx as u32)).map(|r| unsafe { r.NodeInformation.GlobalInformation.RunningTime });
                    node.idle = if current.is_some_and(|v| v > 0) { 0 } else { DORMANT };
                    if node.idle == 0 && first_active.is_none() {
                        first_active = Some(idx);
                    }
                    node.last = current.map(|v| (v, now));
                }
                if let Some(idx) = first_active {
                    a.primary = idx;
                }
                a.seeded = true;
                continue;
            }
            for idx in nodes_to_poll(&a.nodes, a.primary, &mut a.probe, dormant_probes) {
                let current = statistics(a.luid, Some(idx as u32)).map(|r| unsafe { r.NodeInformation.GlobalInformation.RunningTime });
                if let Some(busy) = update_node(&mut a.nodes[idx], &mut a.primary, idx, current, now) {
                    out.gpu = Some(busy.max(out.gpu.unwrap_or_default()));
                }
            }
        }
        if !out.gpu_deferred {
            // The tiny bar sparkline does not need 2-second WDDM engine polls, and the bar asks every six;
            // keep full rate whenever the live performance panel is open.
            self.gpu_due = (!gpu_panel && out.gpu.is_some()).then_some(now + Duration::from_secs(5));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bar_defers_gpu_node_walks_while_open_panel_stays_live() {
        let now = Instant::now();
        let mut sensors = Sensors { gpu_due: Some(now + Duration::from_secs(6)), refresh: Some(now + Duration::from_secs(60)), ..Default::default() };
        assert!(sensors.sample_visible(false, true, false, false).gpu_deferred);
        assert!(sensors.sample_visible(false, true, true, false).gpu_deferred);
        assert!(!sensors.sample_visible(false, true, false, true).gpu_deferred);
        assert!(sensors.gpu_due.is_none());
        sensors.gpu_due = Some(now + Duration::from_secs(6));
        sensors.release();
        assert!(sensors.gpu_due.is_none());
    }
    #[test]
    fn active_nodes_stay_hot_and_dormant_nodes_rotate_and_wake() {
        let t0 = Instant::now();
        let mut nodes =
            vec![Node { last: Some((100, t0)), idle: 0 }, Node { last: Some((0, t0)), idle: DORMANT }, Node { last: Some((0, t0)), idle: DORMANT }, Node { last: Some((0, t0)), idle: DORMANT }];
        let mut primary = 0;
        let mut probe = 0;
        assert_eq!(nodes_to_poll(&nodes, primary, &mut probe, 1), vec![0, 1]);
        assert_eq!(nodes_to_poll(&nodes, primary, &mut probe, 1), vec![0, 2]);
        assert_eq!(nodes_to_poll(&nodes, primary, &mut probe, 1), vec![0, 3]);
        // Waking a dormant node promotes it to active immediately.
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(update_node(&mut nodes[2], &mut primary, 2, Some(5_000_000), t1), Some(0.5));
        assert_eq!(nodes[2].idle, 0);
        assert_eq!(primary, 2);
        assert_eq!(nodes_to_poll(&nodes, primary, &mut probe, 1), vec![0, 2, 1]);
    }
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
