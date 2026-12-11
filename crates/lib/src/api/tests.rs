use super::{FundSummary, Operation, normalize_fund_summary_list};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

fn resolve_api_dataset_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let candidates = [
        manifest.join("../../datasets/api"),
        manifest.join("../../../datasets/api"),
    ];
    for candidate in candidates {
        if candidate.exists() {
            return candidate;
        }
    }
    panic!("datasets/api not found from {}", manifest.display());
}

fn contains_key_recursive(value: &serde_json::Value, target: &str) -> bool {
    match value {
        serde_json::Value::Object(map) => {
            if map.contains_key(target) {
                return true;
            }
            map.values().any(|v| contains_key_recursive(v, target))
        }
        serde_json::Value::Array(items) => items.iter().any(|v| contains_key_recursive(v, target)),
        _ => false,
    }
}

#[test]
fn typed_default_payloads_match_dynamic_defaults() {
    for op in [
        Operation::FonBilgiGetir,
        Operation::FonProfilDtyGetir,
        Operation::FonGetiriBazliBilgiGetir,
    ] {
        assert_eq!(
            op.default_payload_typed(),
            Some(op.default_payload()),
            "{op:?}"
        );
    }
}

#[test]
fn normalize_fund_summary_from_data_array() {
    let input = json!({
        "data": [
            {"fonKodu": "ABC123", "fonUnvan": "Fund A"},
            {"fonKod": "XYZ789", "unvan": "Fund B"}
        ]
    });
    let result = normalize_fund_summary_list(&input);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].fund_code.as_deref(), Some("ABC123"));
    assert_eq!(result[0].fund_name.as_deref(), Some("Fund A"));
    assert_eq!(result[1].fund_code.as_deref(), Some("XYZ789"));
    assert_eq!(result[1].fund_name.as_deref(), Some("Fund B"));
}

#[test]
fn normalize_fund_summary_from_result_list() {
    let input = json!({
        "resultList": [
            {"fonKodu": "RSLT01", "fonUnvan": "Result Fund"}
        ],
        "data": [
            {"fonKodu": "DATA01", "fonUnvan": "Data Fund"}
        ]
    });
    let result = normalize_fund_summary_list(&input);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].fund_code.as_deref(), Some("RSLT01"));
    assert_eq!(result[0].fund_name.as_deref(), Some("Result Fund"));
}

#[test]
fn normalize_fund_summary_single_object() {
    let input = json!({"fonKodu": "SINGLE", "fonUnvan": "Single Fund"});
    let result = normalize_fund_summary_list(&input);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].fund_code.as_deref(), Some("SINGLE"));
    assert_eq!(result[0].fund_name.as_deref(), Some("Single Fund"));
}

#[test]
fn fund_summary_human_line_missing_fields() {
    let empty = FundSummary::default();
    assert_eq!(empty.human_line(), " ()");

    let name_only = FundSummary {
        fund_name: Some("Only Name".to_string()),
        fund_code: None,
    };
    assert_eq!(name_only.human_line(), "Only Name ()");

    let code_only = FundSummary {
        fund_name: None,
        fund_code: Some("CODE".to_string()),
    };
    assert_eq!(code_only.human_line(), " (CODE)");
}

#[test]
// Dataset/file-I/O contract test: no unsafe code involved and very slow under Miri.
#[cfg_attr(miri, ignore)]
fn operation_payload_contract_matches_captured_input_keys() {
    for op in Operation::ALL {
        let payload = op.default_payload();
        assert!(
            payload.is_object(),
            "default payload for {op:?} should be a JSON object"
        );
    }

    let expected_contracts: Vec<(Operation, Vec<&str>)> = vec![
        (Operation::FonBilgiGetir, vec!["dil", "fonKodu"]),
        (
            Operation::FonProfilDtyGetir,
            vec!["dil", "fonKodu", "periyod"],
        ),
        (
            Operation::FonGetiriBazliBilgiGetir,
            vec!["dil", "fonTipi", "fonTurKod", "fonGrubu"],
        ),
        (Operation::GetLogo, vec!["memberCodes"]),
        (Operation::GetBanners, vec!["dil", "cacheTTL"]),
    ];

    for (op, keys) in expected_contracts {
        let payload = op.default_payload();
        let obj = payload
            .as_object()
            .unwrap_or_else(|| panic!("default payload should be object for {op:?}"));
        for key in keys {
            assert!(
                obj.contains_key(key),
                "default payload for {op:?} is missing expected key '{key}'"
            );
        }
    }
}

#[test]
// Dataset/file-I/O contract test: no unsafe code involved and very slow under Miri.
#[cfg_attr(miri, ignore)]
fn endpoint_response_contract_has_expected_shape_and_keys() {
    let dataset_root = resolve_api_dataset_root();
    let metadata_path = dataset_root.join("metadata.json");
    let metadata: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&metadata_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {}", metadata_path.display(), e)),
    )
    .unwrap_or_else(|e| panic!("invalid metadata JSON {}: {}", metadata_path.display(), e));

    let endpoints = metadata["endpoints"]
        .as_array()
        .unwrap_or_else(|| panic!("metadata endpoints should be array"));

    for endpoint in endpoints {
        let name = endpoint["name"]
            .as_str()
            .unwrap_or_else(|| panic!("endpoint name should be string"));
        let base_dir = dataset_root.join(name);
        let output_path = base_dir.join("output.body");
        if !output_path.exists() {
            continue;
        }

        let output_json: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(&output_path)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", output_path.display(), e)),
        )
        .unwrap_or_else(|e| panic!("invalid response JSON {}: {}", output_path.display(), e));

        assert!(
            output_json.is_array() || output_json.is_object(),
            "response contract for {name} must be object or array"
        );

        let keys_path = base_dir.join("keys.txt");
        if keys_path.exists() {
            let expected_keys: Vec<String> = serde_json::from_str(
                &fs::read_to_string(&keys_path)
                    .unwrap_or_else(|e| panic!("failed to read {}: {}", keys_path.display(), e)),
            )
            .unwrap_or_else(|e| panic!("invalid keys JSON {}: {}", keys_path.display(), e));

            for expected in expected_keys {
                assert!(
                    contains_key_recursive(&output_json, &expected),
                    "response contract for {name} missing expected key '{expected}'"
                );
            }
        }
    }
}

#[test]
fn date_helpers_pick_completed_periods() {
    use chrono::NaiveDate;
    let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
    // Monday -> previous Friday
    assert_eq!(
        crate::api::dates::last_business_day_before(d(2026, 12, 7)),
        d(2026, 12, 4)
    );
    // Saturday -> Friday
    assert_eq!(
        crate::api::dates::last_business_day_before(d(2026, 12, 5)),
        d(2026, 12, 4)
    );
    assert_eq!(
        crate::api::dates::previous_iso_week_of(d(2026, 12, 5)),
        ("2026".to_string(), "48".to_string())
    );
    // first week of the year rolls back to the previous ISO year
    assert_eq!(
        crate::api::dates::previous_iso_week_of(d(2027, 1, 6)).0,
        "2026"
    );
    assert_eq!(
        crate::api::dates::months_ago_of(d(2026, 1, 15), 1),
        (2025, 12)
    );
    assert_eq!(
        crate::api::dates::months_ago_of(d(2026, 12, 5), 2),
        (2026, 10)
    );
}

#[test]
fn previous_month_is_zero_padded_and_rolls_over_the_year() {
    use chrono::NaiveDate;
    let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
    let pm = crate::api::dates::previous_month_of;
    assert_eq!(pm(d(2026, 3, 31)), ("2026".to_string(), "02".to_string()));
    assert_eq!(pm(d(2026, 1, 1)), ("2025".to_string(), "12".to_string()));
    assert_eq!(pm(d(2026, 11, 15)), ("2026".to_string(), "10".to_string()));

    // The public wrapper reads today's date: check only its shape.
    let (y, m) = crate::api::dates::previous_month();
    assert!(y.parse::<i32>().is_ok_and(|y| y > 2000), "year {y:?}");
    assert_eq!(m.len(), 2, "month {m:?}");
    assert!(
        m.parse::<u32>().is_ok_and(|m| (1..=12).contains(&m)),
        "month {m:?}"
    );
}

#[test]
fn new_frontend_operations_are_registered() {
    let expected = [
        (Operation::FonTurGetir, "/api/funds/fonTurGetir"),
        (Operation::FonGrupGetir, "/api/funds/fonGrupGetir"),
        (
            Operation::FonAlSatEkranValorHesapla,
            "/api/funds/fonAlSatEkranValorHesapla",
        ),
        (
            Operation::FonGnlBlgSiraliGetirDosya,
            "/api/funds/fonGnlBlgSiraliGetirDosya",
        ),
        (
            Operation::DagilimSiraliGetirDosya,
            "/api/funds/dagilimSiraliGetirDosya",
        ),
        (
            Operation::GetFplFonTurBazliIslemHacmi,
            "/api/statistics/tefas/getFplFonTurBazliIslemHacmi",
        ),
        (
            Operation::GetFplUyeTipiBazliIslemHacmi,
            "/api/statistics/tefas/getFplUyeTipiBazliIslemHacmi",
        ),
    ];
    for (op, endpoint) in expected {
        assert_eq!(op.spec().endpoint, endpoint);
        assert!(!op.description().is_empty());
    }
}

#[test]
fn fund_returns_payload_uses_current_field_names() {
    let p = Operation::FonGetiriBazliBilgiGetir.default_payload();
    for key in [
        "donemGetiri1a",
        "donemGetiriyb",
        "donemGetiri5y",
        "getiriOrani",
    ] {
        assert!(p.get(key).is_some(), "missing {key}");
    }
    // the old names make the server answer `resultList: null`
    assert!(p.get("donem1a").is_none());
    assert_eq!(p["islem"], 1);
    assert_eq!(p["calismaTipi"], 2);
}

#[test]
fn stats_payloads_never_send_empty_period() {
    for op in [
        Operation::GetFplUyeBazliIslemHacmi,
        Operation::GetFplFonBazliIslemHacmi,
        Operation::GetBefasUyeBazliIslemHacmi,
        Operation::GetFplUyeTipiBazliIslemHacmi,
    ] {
        let p = op.default_payload();
        assert!(p["yil"].as_str().is_some_and(|s| s.len() == 4), "{op:?}");
        assert!(p["hafta"].as_str().is_some_and(|s| s.len() == 2), "{op:?}");
    }
}
