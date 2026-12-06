# Fikirler ve Yol Haritası

Projenin mevcut yetenekleri (fiyat/getiri/portföy verisi, platform durumu, değişiklik
takibi, endpoint snapshot'ları, HTTP API, kap-cli bağlantısı) üzerine kurulabilecek
fikirler. Kolay ve faydalıdan iddialıya doğru sıralıdır.

**Önerilen ilk üçlü:** Fon nöbetçisi + MCP sunucusu + SQLite arşivi. Altyapının çoğu
hazır; üçü birlikte projeyi "veri çeken araç"tan "fon piyasasını izleyen sisteme" taşır.

## 1. Uyarı ve takip

- [ ] **Fon nöbetçisi** — `tefas changes` her gün GitHub Actions cron ile çalışır; fon
  işleme kapandığında, adı değiştiğinde veya alıma kapandığında Telegram / e-posta /
  GitHub issue bildirimi gönderir. Eksik olan yalnızca bildirim kanalı.
- [ ] **Portföyüm alarmı** — kullanıcı elindeki fonları bir dosyaya yazar
  (`TLY: 1200 pay`); fonlardan biri satışa kapanırsa, tasfiyeye girerse veya sert
  düşerse uyarı verir.
- [ ] **KAP ile birleşik zaman çizelgesi** — fonun fiyat grafiği üzerine kap-cli'den
  gelen KAP bildirimleri işaretlenir; "fiyat neden düştü?" sorusu tek ekranda cevaplanır.

## 2. Analiz

- [ ] **Fon röntgeni** — `fonProfilDtyGetir` portföy dağılımından iki fonun benzerliği
  hesaplanır. "Bu iki fon aslında aynı şeyi mi alıyor?" sorusunu cevaplar; yüksek
  ücretli bir fonun ucuz eşini bulur.
- [ ] **Gerçek getiri** — yönetim ücreti ve enflasyon (TÜFE) düşüldükten sonraki
  getiriye göre sıralama.
- [ ] **Para akışı haritası** — TEFAS/BEFAS haftalık işlem hacimlerinden "bu hafta para
  hangi fon türüne aktı?" (para piyasası, hisse, altın...).
- [ ] **Mezarlık raporu** — pasif ve işleme kapalı fonların tarihçesi: hangi kurucu kaç
  fonunu kapattı, kapanmadan önceki 6 ayda büyüklük nasıl değişti. Buradan bir
  "kapanma riski" skoru türetilebilir.

## 3. Yapay zeka

- [ ] **MCP sunucusu** — `serve` uç noktalarını MCP araçları olarak sunmak. Claude
  Desktop'ta "TLY ne durumda, KAP'ta son ne dedi?" sorusu tefas ve kap-cli araçlarını
  birlikte çağırır. Skill'in doğal devamı.
- [ ] **Doğal dille fon tarama** — "Son 1 yılda %50+ getirmiş, yönetim ücreti %2'nin
  altında, TEFAS'ta işlem gören hisse fonları" cümlesini `fonGetiriBazliBilgiGetir` ve
  `fonYonetimBazliBilgiGetir` filtrelerine çevirmek.
- [ ] **Haftalık fon bülteni** — her pazartesi otomatik rapor: en çok kazandıran ve
  kaybettiren fonlar, kapanan/açılan fonlar, para akışı, öne çıkan KAP bildirimleri.

## 4. Veri altyapısı

- [ ] **Zaman makinesi** — günlük çekimleri SQLite/DuckDB'ye yazmak (kap-cli'deki
  `kapetl` ile aynı yaklaşım). TEFAS'ın artık göstermediği eski fiyatlar, silinen fonlar
  ve eski adlar korunur; iki veritabanı birleşince Türkiye fon piyasasının yerel arşivi
  oluşur.
- [ ] **Açık veri seti** — arşivi haftalık CSV/Parquet olarak Hugging Face veya
  Kaggle'a yüklemek.
- [ ] **Site değişikliği bekçisi** — `snapshot verify` her gece CI'da çalışır; TEFAS API
  değiştiğinde değişen alanlar otomatik olarak issue'ya yazılır.

## 5. Arayüz ve dağıtım

- [ ] **Terminal paneli (TUI)** — `tefas tui`: ratatui ile favori fonlar, küçük fiyat
  grafikleri (sparkline), durum renkleri.
- [ ] **WASM / tarayıcı eklentisi** — TEFAS fon sayfasına "KAP'ta son bildirimler" ve
  "benzer ama daha ucuz fonlar" kutuları eklemek.
- [ ] **pip paketi** — Rust çekirdeğini PyO3 ile `pip install tefas` olarak sunmak;
  pandas DataFrame'e tek satırda erişim.
