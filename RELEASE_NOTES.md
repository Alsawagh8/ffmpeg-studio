### 🔧 إصلاحات إضافية في v0.4.8-1
* تنبيه وحماية تلقائية لترميز **`libsvtav1`** (الذي يدعم `4:2:0` فقط) عند اختيار `4:2:2` أو `4:4:4`.
* **إيقاف آمن للتحويل (`q`)** يحفظ ترويسة الفيديو ليظل الجزء المحوّل قابلاً للتشغيل دون تلف مع إظهار رسالة الإيقاف الرسمية لـ `FFmpeg`.

---

## 🇸🇦 ما الجديد في الإصدار v0.4.8
* **إصلاح الأخطاء وإضافة تحسينات عامة** في الأداء واستقرار التحويل والمعاينة الفورية.
* **إضافة فورمات البكسل (`4:2:0` / `4:2:2` / `4:4:4`)** مع دعم تحويل الفيديو إلى **`4:2:2` و `4:4:4`** عتادياً على كرت الشاشة المدمج **`Intel QSV`** واكتشاف دعم العتاد تلقائياً.
* **إضافة استوديو قص الفيديو الدقيق (`Trim Studio`)** بمعاينة حية للإطارات وأزرار تحريك بالثواني وأجزاء الثانية.
* **قائمة معامل الجودة الذكية (`CRF / CQ / QP`)** مع خيار القيمة المخصصة (`Custom`).
* **ضبط تناسق الخط العربي** وثبات أبعاد الواجهة مع الأوامر الطويلة.

---

## 🇺🇸 What's New in v0.4.8
* **Bug fixes and general improvements** in encoding stability and preview responsiveness.
* **Pixel Format / Chroma Subsampling (`4:2:0` / `4:2:2` / `4:4:4`)** including hardware **`4:2:2` & `4:4:4`** encoding on **`Intel QSV`** integrated graphics with automatic hardware capability detection.
* **Precision Video Trim Studio** with live frame preview and second / sub-second stepping controls.
* **Smart Quality Factor (`CRF / CQ / QP`) dropdown** with a custom value option.
* **Refined Arabic typography and layout alignment** for long FFmpeg commands.
