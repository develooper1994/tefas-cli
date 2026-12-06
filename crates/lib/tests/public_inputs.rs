//! Types that public functions take as input must be constructible outside
//! the crate even though they are `#[non_exhaustive]`.

use tefas::analysis::{FundRow, PricePoint, ScreenQuery, filter_table};
use tefas::media::image::{ImageOutputFormat, ImageRecord, convert_base64_records_to_images};
use tefas::report::{KapEvent, timeline_html};

const ONE_PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

#[test]
fn image_records_can_be_built_and_converted() {
    let dir = std::env::temp_dir().join(format!("tefas-public-inputs-{}", std::process::id()));
    let records = [ImageRecord::new("logo", ONE_PIXEL_PNG)];
    let stats = convert_base64_records_to_images(
        &records,
        dir.to_str().expect("utf-8 temp dir"),
        ImageOutputFormat::Png,
        90,
        false,
    )
    .expect("conversion runs");
    assert_eq!((stats.wrote, stats.errors), (1, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn report_and_analysis_inputs_can_be_built() {
    let mut p1 = PricePoint::default();
    p1.date = "2026-12-01".into();
    p1.price = 1.0;
    let mut p2 = p1.clone();
    p2.date = "2026-12-02".into();
    p2.price = 1.1;
    let mut event = KapEvent::default();
    event.date = "2026-12-02".into();
    event.title = "Duyuru".into();
    let html = timeline_html("TLY", "Test", &[p1, p2], &[event]);
    assert!(html.contains("TLY"));

    let mut row = FundRow::default();
    row.code = "TLY".into();
    assert_eq!(filter_table(vec![row], &ScreenQuery::default()).len(), 1);
}
