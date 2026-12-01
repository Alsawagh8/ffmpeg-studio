<div dir="rtl" align="right">

## 🇸🇦 ما الجديد في الإصدار v0.4.8-3

* **تحسين نسخة Windows:** إضافة دعم خطوط الإيموجي والرموز (`Segoe UI Emoji / Symbol`) وأيقونات النظام الأصلية لتظهر جميع العلامات والأزرار بوضوح تام على ويندوز.
* **إصلاحات وتحسينات عامة:** تصحيح نص تنبيه توافق الألوان وتناسق الواجهة.
* **إيقاف آمن للتحويل (`q`):** حفظ ترويسة الفيديو عند الإيقاف اليدوي ليظل الجزء المحوّل قابلاً للتشغيل بدون تلف مع إظهار رسالة الإيقاف الرسمية لـ `FFmpeg`.
* **فورمات البكسل (`4:2:0` / `4:2:2` / `4:4:4`):** دعم التحويل العتادي إلى `4:2:2` و `4:4:4` على كرت الشاشة المدمج `Intel QSV` مع حماية تلقائية للترميزات التي تدعم `4:2:0` فقط مثل `libsvtav1`.
* **استوديو قص الفيديو الدقيق (`Trim Studio`):** معاينة فورية للإطارات وأزرار تحريك بالثواني وأجزاء الثانية.

</div>

---

## 🇺🇸 What's New in v0.4.8-3

* **Windows UI & Icons Polish:** Bundled `Segoe UI Emoji / Symbol` fontconfig mapping and native GTK4 symbolic icons so all button icons and indicators render crisply on Windows.
* **Bug fixes and general improvements:** Refined chroma warning wording and overall UI alignment.
* **Graceful Stop (`q`):** Cleanly finalizes video headers when cancelled mid-encode so partial output files remain playable, displaying FFmpeg's official quit notice.
* **Pixel Format / Chroma Subsampling (`4:2:0` / `4:2:2` / `4:4:4`):** Hardware `4:2:2` and `4:4:4` encoding support on `Intel QSV` integrated graphics, plus automatic safeguards for `4:2:0`-only encoders like `libsvtav1`.
* **Precision Video Trim Studio:** Live frame scrubbing with second and sub-second stepping controls.
