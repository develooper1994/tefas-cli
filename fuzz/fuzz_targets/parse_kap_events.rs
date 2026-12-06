#![no_main]
use libfuzzer_sys::fuzz_target;

// kap-cli / kapetl JSON -> KAP events. Any valid JSON value must be accepted.
fuzz_target!(|data: &[u8]| {
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) {
        let _ = tefas::report::parse_kap_events(&v);
    }
});
