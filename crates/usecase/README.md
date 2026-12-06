# tefas-usecase

Batch planlama ve concurrency politikası katmanı. Ağ erişimi yapmaz; yalnızca
istekleri plana dönüştürür:

- `build_query_batch_plan` (`QueryBatchRequest` → `QueryBatchPlan`)
- `build_fundpage_batch_plan` (`FundpageBatchRequest` → `FundpageBatchPlan`)
- `build_fetch_batch_plan` (`FetchBatchRequest` → `FetchBatchPlan`)

Planlar `tefas` (lib) crate'indeki executor'lar tarafından çalıştırılır.
