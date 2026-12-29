//! Read the same WDDM counters as the performance island, without elevation.
fn main() {
    let mut sensors = smooth_platform::sensors::Sensors::default();
    for _ in 0..5 {
        let r = sensors.sample(false, true, true);
        println!("GPU % {:?}, GPU °C {:?}", r.gpu.map(|v| v * 100.), r.gpu_temperature.map(|v| v * 100.));
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
