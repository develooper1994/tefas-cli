#![no_main]
use libfuzzer_sys::fuzz_target;

// Free-text trading status ("Fon Alımına Kapalı" ...); diacritic folding must
// handle arbitrary Unicode without panicking on char boundaries.
fuzz_target!(|data: &[u8]| {
    let s = String::from_utf8_lossy(data);
    let st = tefas::status::parse_trading_text(&s);
    assert_eq!(st.text, s.trim());
});
