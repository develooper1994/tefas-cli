#![no_main]
use libfuzzer_sys::fuzz_target;

// Turkish screening sentence -> ScreenQuery. Exercises number/percent parsing
// and byte/char index arithmetic on arbitrary Unicode input.
fuzz_target!(|data: &[u8]| {
    let s = String::from_utf8_lossy(data);
    let a = tefas::analysis::parse_natural(&s);
    // Deterministic: same input, same query.
    assert_eq!(a, tefas::analysis::parse_natural(&s));
});
