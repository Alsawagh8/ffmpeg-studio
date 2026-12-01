<div dir="rtl" align="right">

## 🇸🇦 ما الجديد في الإصدار v0.4.8-1

* **إصلاحات وتحسينات عامة:** تحسين الاستقرار وسرعة المعاينة الحية وتناسق الواجهة.
* **إيقاف آمن للتحويل (`q`):** حفظ ترويسة الفيديو عند الإيقاف اليدوي ليظل الجزء المحوّل قابلاً للتشغيل بدون تلف مع إظهار رسالة الإيقاف الرسمية لـ `FFmpeg`.
* **فورمات البكسل (`4:2:0` / `4:2:2` / `4:4:4`):** دعم التحويل العتادي إلى `4:2:2` و `4:4:4` على كرت الشاشة المدمج `Intel QSV` مع تنبيه وحماية تلقائية للترميزات التي تدعم `4:2:0` فقط مثل `libsvtav1`.
* **استوديو قص الفيديو الدقيق (`Trim Studio`):** معاينة فورية للإطارات وأزرار تحريك بالثواني وأجزاء الثانية.
* **قائمة معامل الجودة الذكية (`CRF / CQ / QP`):** خيارات جاهزة مع خيار القيمة المخصصة (`Custom`).

</div>

---

## 🇺🇸 What's New in v0.4.8-1

* **Bug fixes and general improvements:** Better encoding stability, preview responsiveness, and UI layout alignment.
* **Graceful Stop (`q`):** Cleanly finalizes video headers when cancelled mid-encode so partial output files remain playable, displaying FFmpeg's official quit notice.
* **Pixel Format / Chroma Subsampling (`4:2:0` / `4:2:2` / `4:4:4`):** Hardware `4:2:2` and `4:4:4` encoding support on `Intel QSV` integrated graphics, plus automatic detection and safeguards for `4:2:0`-only encoders like `libsvtav1`.
* **Precision Video Trim Studio:** Live frame scrubbing with second and sub-second stepping controls.
* **Smart Quality Factor (`CRF / CQ / QP`) dropdown:** Ready-made presets with a `Custom` numeric input option.
