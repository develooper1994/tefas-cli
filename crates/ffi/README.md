# tefas-ffi

`tefas` kütüphanesi için C ABI (cdylib/staticlib). crates.io'da yayımlanmaz.
Başlık dosyası: [include/tefas_ffi.h](include/tefas_ffi.h) (cbindgen ile üretilir).

| Fonksiyon | Açıklama |
|-----------|----------|
| `tefas_version()` | Sürüm metni |
| `tefas_parse_document_json(...)` | Fon sayfası HTML'ini JSON'a çevirir |
| `tefas_fetch_text_default(...)` | Varsayılan ayarlarla URL metni çeker |
| `tefas_query_operation_json_default(...)` | TEFAS API operasyonu çalıştırır |
| `tefas_free_string(ptr)` | Kütüphanenin döndürdüğü her metni serbest bırakır |

Hatalar `out_err` çıkış parametresiyle döner; dönen her `char*`
`tefas_free_string` ile serbest bırakılmalıdır.

```bash
cargo build --release -p tefas-ffi
```
