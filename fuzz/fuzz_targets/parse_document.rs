#![no_main]
use libfuzzer_sys::fuzz_target;

// Fund detail page parser: HTML + Next.js RSC payloads. Must never panic.
fuzz_target!(|data: &[u8]| {
    let s = String::from_utf8_lossy(data);
    let _ = tefas::parser::fund_page::parse_document(&s);
    let _ = tefas::parser::fund_page::parse_document_typed(&s);
});
