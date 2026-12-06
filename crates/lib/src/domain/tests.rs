use super::*;

#[test]
fn query_operation_name_roundtrip() {
    let op = QueryOperationName::new("fonBilgiGetir");
    assert_eq!(op.as_str(), "fonBilgiGetir");
}
