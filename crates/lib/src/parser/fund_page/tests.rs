use super::*;

#[test]
fn extract_next_f_string_payloads_decodes_json_literals() {
    let html = r#"
    <script>
    self.__next_f.push([1,"{\"fonKodu\":\"AC5\",\"isinKodu\":\"TRXYZ\"}"]);
    self.__next_f.push([2,"{\"kapLink\":\"https://kap.org.tr/test\"}"]);
    </script>
    "#;

    let payloads = extract_next_f_string_payloads(html);
    assert_eq!(payloads.len(), 2);
    assert!(payloads[0].contains("\"fonKodu\":\"AC5\""));
    assert!(payloads[1].contains("\"kapLink\":"));
}

#[test]
fn extract_rsc_fast_fields_collects_known_profile_fields() {
    let html = r#"
    <script>
    self.__next_f.push([1,"{\"fonKodu\":\"AC5\",\"isinKodu\":\"TRYAT123\"}"]);
    self.__next_f.push([2,"{\"kapLink\":\"https://kap.org.tr/tr/Bildirim/1\"}"]);
    </script>
    "#;

    let payloads = extract_next_f_string_payloads(html);
    let out = extract_rsc_fast_fields_from_payloads(&payloads);
    assert_eq!(out.get("fon_kodu").and_then(|v| v.as_str()), Some("AC5"));
    assert_eq!(
        out.get("isin_kodu").and_then(|v| v.as_str()),
        Some("TRYAT123")
    );
    assert_eq!(
        out.get("kap_bilgi_adresi").and_then(|v| v.as_str()),
        Some("https://kap.org.tr/tr/Bildirim/1")
    );
}

#[test]
fn extract_rsc_fast_fields_collects_numeric_fields() {
    let html = r#"
    <script>
    self.__next_f.push([1,"{\"fonToplamDeger\":\"1.234.567,89\",\"pazarPayi\":\"2,50\",\"fonRiskDegeri\":\"4 / 7\"}"]);
    </script>
    "#;

    let payloads = extract_next_f_string_payloads(html);
    let out = extract_rsc_fast_fields_from_payloads(&payloads);
    assert_eq!(
        out.get("fon_toplam_deger_tl")
            .and_then(|v| v.as_f64())
            .map(|v| (v * 100.0).round() / 100.0),
        Some(1234567.89)
    );
    assert_eq!(
        out.get("pazar_payi_raw_pct").and_then(|v| v.as_f64()),
        Some(2.5)
    );
    assert_eq!(out.get("fon_risk_degeri").and_then(|v| v.as_i64()), Some(4));
}

#[test]
fn parse_balanced_handles_multibyte_prefix_and_nested_strings() {
    let html =
        "Önek içerik self.__next_f.push([1,{\"metin\":\"ç) [kal]\",\"nested\":[{\"x\":1}]}]); son";
    let open = html.find('(').unwrap();

    let (slice, end) = parse_balanced(html, open, '(', ')').unwrap();

    assert_eq!(
        slice,
        "([1,{\"metin\":\"ç) [kal]\",\"nested\":[{\"x\":1}]}])"
    );
    assert_eq!(html.as_bytes()[end], b')');
    assert!(html.is_char_boundary(end));
}

#[test]
fn fund_code_token_filter_rejects_i18n_labels() {
    assert!(super::looks_like_fund_code("\"AAL\""));
    assert!(super::looks_like_fund_code("\\\"TLY\\\""));
    assert!(super::looks_like_fund_code("\"AC5\""));
    assert!(!super::looks_like_fund_code("\"Fon Kodu\""));
    assert!(!super::looks_like_fund_code("\\\"Fon Kodu\\\""));
    assert!(!super::looks_like_fund_code("null"));
}

/// Regression (fuzz): the 8000-byte "Fon Bilgisi" window must not split a
/// multi-byte character.
#[test]
fn info_scope_window_respects_char_boundaries() {
    for pad in 0..4 {
        let mut html = String::from("<h3>Fon Bilgisi</h3>");
        html.push_str(&"a".repeat(pad));
        while html.len() < 9000 {
            html.push('ı');
        }
        let _ = parse_document(&html);
        let _ = parse_document_typed(&html);
    }
}

#[test]
fn json_number_maps_non_finite_values_to_null() {
    assert_eq!(json_number(1.5), serde_json::json!(1.5));
    assert_eq!(json_number(f64::NAN), Value::Null);
    assert_eq!(json_number(f64::INFINITY), Value::Null);
}

#[test]
fn every_static_regex_compiles() {
    // The statics `expect` on construction; force them all so a bad pattern
    // fails here instead of at the first parse in production.
    let _ = &*FALLBACK_LABEL_MATCHER;
    for re in [
        &*THOUSANDS_RE,
        &*TRAILING_COMMA_RE,
        &*TITLE_RE,
        &*SERIES_KEY_RE,
        &*XAXIS_KEY_RE,
        &*H3_VARLIK_RE,
        &*TABLE_RE,
        &*TR_RE,
        &*CELL_RE,
        &*FUND_NAME_ID_RE,
        &*H6_RE,
        &*MAIN_INDICATORS_RE,
        &*LI_RE,
        &*SPAN_RE,
        &*LI_LABEL_RE,
        &*P_PAIR_RE,
        &*INFO_SCOPE_RE,
        &*DETAILS_VIEW_TABLE_RE,
        &*ANCHOR_HREF_RE,
        &*SERIES_INIT_RE,
        &*KAP_LINK_RE,
    ] {
        assert!(!re.as_str().is_empty());
    }
}

#[test]
fn non_finite_numbers_in_page_do_not_panic() {
    let html = "<h3>Fon Bilgisi</h3><p>Fon Toplam Değer</p><p>inf</p><p>Pazar Payı</p><p>NaN</p>";
    let _ = parse_document(html);
}
