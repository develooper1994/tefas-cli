# tefas-cli tarayıcı eklentisi (Manifest V3)

TEFAS fon detay sayfalarına (`https://www.tefas.gov.tr/tr/fon-detayli-analiz/<KOD>`)
sağ altta küçük bir panel ekler:

- **İşlem durumu** — platform durumu (aktif / işleme kapalı / pasif), alım ve satım
  açık mı, tasfiye uyarısı (`/status/{kod}`).
- **Benzer ama daha ucuz** — portföy dağılımı benzeyen ve yönetim ücreti daha düşük
  fonlar (`/similar/{kod}?cheaper=true`).
- **KAP** — fonun KAP sayfası (TEFAS sayfasındaki "KAP Bilgi Adresi"), KAP bildirim
  sorgu ekranı ve fon koduyla KAP araması.

Veriler yerel `tefas serve` HTTP API'sinden gelir; eklenti başka hiçbir sunucuya
istek göndermez. İstekler arka plandaki service worker'da yapılır, TEFAS sayfası
yerel sunucuyla doğrudan konuşmaz; uzaktan gelen veri sayfaya yalnızca metin olarak
(`textContent`) yazılır.

## Kurulum

1. API'yi başlatın:

   ```bash
   tefas serve            # varsayılan: http://127.0.0.1:8787
   ```

2. Chrome / Edge / Brave: `chrome://extensions` → **Geliştirici modu** → **Paketlenmemiş
   öğe yükle** → bu dizini (`extensions/browser`) seçin.

   Firefox (128+): `about:debugging#/runtime/this-firefox` → **Geçici eklenti yükle** →
   `manifest.json`.

3. Bir fon sayfası açın, ör. <https://www.tefas.gov.tr/tr/fon-detayli-analiz/TLY>.

## Ayarlar

Eklenti seçeneklerinden API adresi değiştirilebilir (ör. `http://192.168.1.10:8787`).
Varsayılan `127.0.0.1:8787` dışındaki bir adres kaydedilirken tarayıcı o adres için
izin ister (`optional_host_permissions`). **Bağlantıyı dene** düğmesi `/health`
uç noktasını çağırır.

## İzinler

| İzin | Neden |
|---|---|
| `storage` | API adresini saklamak |
| `http://127.0.0.1:8787/*`, `http://localhost:8787/*` | yerel `tefas serve` |
| içerik betiği: `https://www.tefas.gov.tr/tr/fon-detayli-analiz/*` | paneli eklemek |

## Geliştirme

Derleme adımı yoktur; dosyaları düzenleyip `chrome://extensions` sayfasında eklentiyi
yeniden yükleyin. CI, `manifest.json`'u ve JS sözdizimini denetler.
