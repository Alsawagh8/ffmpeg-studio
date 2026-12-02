## 🇺🇸 What's New in v0.4.9-3

* **Intel QuickSync VP9 (`vp9_qsv`) Hardware Encoding Fix:** Automatically enables Low-Power VDENC (`-low_power 1`) and CQP quality mode (`-q:v`) when `vp9_qsv` is selected, preventing `device failed (-17)` errors on modern Intel GPUs.
* **Extract Video Frames (`📸 Video Tab`):** Extract a single frame at a timestamp, 1 frame every N seconds, or automatic scene-change keyframes (`-fps_mode vfr`) into `JPEG`, `PNG`, `WebP`, or `AVIF` with resolution presets (`1080p`, `720p`, `Original`), GPU decoding (`-hwaccel auto`), quiet background CPU priority, and pre-cached XDG thumbnails.
* **Curated, Ready-to-Use Video Codec Dropdown:** Hidden obsolete/non-video encoders and wired automatic CLI flags for `prores` / `prores_ks` / `prores_aw`, `dnxhd` (`dnxhr_hq`), `ffv1`, and `Vulkan Video GPU` (`h264_vulkan`, `hevc_vulkan`, `av1_vulkan`).
* **Transparent Color-Depth Warnings (`10-bit / 12-bit`):** Explicit warnings when selecting `10-bit` with `h264_vulkan` (8-bit only) or `12-bit` with GPU encoders / `libsvtav1` (up to 10-bit only).
* **Flatpak Full FFmpeg & Hardware Acceleration (`QSV` + `VAAPI` + `4K`):** Bundled full `FFmpeg GPL` alongside natively compiled `Intel oneVPL 26.4.3 (QSV)` and `VAAPI.Intel` add-on support.

---

<div dir="rtl" align="right">

## 🇸🇦 ما الجديد في الإصدار v0.4.9-3

* **إصلاح ترميز العتاد Intel QuickSync VP9 (`vp9_qsv`):** تفعيل وضع VDENC منخفض الطاقة (`-low_power 1`) ووضع الجودة CQP (`-q:v`) تلقائياً عند اختيار `vp9_qsv` لمنع خطأ `device failed (-17)` على معالجات وكروت Intel الحديثة.
* **استخراج صور من الفيديو (`📸 تبويب الفيديو`):** استخراج لقطة واحدة عند وقت محدد، أو لقطة كل X ثانية، أو لقطات تغيّر المشهد تلقائياً (`-fps_mode vfr`) بصيغ `JPEG` و `PNG` و `WebP` و `AVIF` مع خيارات الأبعاد (`1080p / 720p / أصلية`)، وفك التشفير عبر كرت الشاشة (`-hwaccel auto`)، وأولوية هادئة للمعالج، وتوليد مصغّرات XDG مسبقاً.
* **قائمة ترميزات فيديو نظيفة وجاهزة للاستخدام الفوري:** إخفاء الترميزات المهجورة أو غير المتعلقة بالفيديو، وضبط الأوامر التلقائية لـ `prores` / `prores_ks` / `prores_aw` و `dnxhd` (`dnxhr_hq`) و `ffv1` وترميزات `Vulkan GPU` (`h264_vulkan` / `hevc_vulkan` / `av1_vulkan`).
* **تحذيرات صريحة لعمق الألوان (`10-bit / 12-bit`):** إظهار تنبيه واضح عند اختيار `10-bit` مع `h264_vulkan` أو `12-bit` مع ترميزات كرت الشاشة و `libsvtav1`.
* **ترقية شاملة لنسخة Flatpak (`FFmpeg` الكاملة + `Intel QSV` + `VAAPI` + معاينة `4K`):** دمج حزمة `FFmpeg GPL` الكاملة مع مكتبة `Intel oneVPL 26.4.3` وإضافة `VAAPI.Intel`.

</div>
