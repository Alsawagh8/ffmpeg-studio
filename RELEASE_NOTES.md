## 🇺🇸 What's New in v0.4.9-2

* **Extract Video Frames (`📸 Video Tab`):** Extract a single frame at a timestamp, 1 frame every N seconds, or automatic scene-change keyframes (`-fps_mode vfr`) into `JPEG`, `PNG`, `WebP`, or `AVIF` with resolution presets (`1080p`, `720p`, `Original`), GPU hardware decoding (`-hwaccel auto`), quiet background CPU priority, and pre-cached XDG thumbnails for instant folder browsing.
* **Curated, Ready-to-Use Video Codec Dropdown:** Hidden obsolete/non-video encoders and wired automatic CLI flags for `prores` / `prores_ks` / `prores_aw`, `dnxhd` (`dnxhr_hq`), `ffv1`, and `Vulkan Video GPU` (`h264_vulkan`, `hevc_vulkan`, `av1_vulkan`).
* **Transparent Color-Depth Warnings (`10-bit / 12-bit`):** Added explicit warnings instead of silent downgrades when selecting `10-bit` with `h264_vulkan` (8-bit only) or `12-bit` with GPU encoders / `libsvtav1` (up to 10-bit only).
* **Flatpak Full FFmpeg & Hardware Acceleration (`QSV` + `VAAPI` + `4K`):** Bundled the full `FFmpeg GPL` build alongside natively compiled `Intel oneVPL 26.4.3 (QSV)` and `VAAPI.Intel` add-on support, enabling `h264_qsv`, `hevc_qsv`, `av1_qsv`, `VAAPI`, and instant 4K large-file preview thumbnails inside Flatpak.

---

<div dir="rtl" align="right">

## 🇸🇦 ما الجديد في الإصدار v0.4.9-2

* **استخراج صور من الفيديو (`📸 تبويب الفيديو`):** استخراج لقطة واحدة عند وقت محدد، أو لقطة كل X ثانية، أو لقطات تغيّر المشهد تلقائياً (`-fps_mode vfr`) بصيغ `JPEG` و `PNG` و `WebP` و `AVIF` مع خيارات الأبعاد (`1080p / 720p / أصلية`)، وفك التشفير عبر كرت الشاشة (`-hwaccel auto`)، وأولوية هادئة للمعالج، وتوليد مصغّرات XDG مسبقاً لتصفح المجلد فوراً دون ضغط.
* **قائمة ترميزات فيديو نظيفة وجاهزة للاستخدام الفوري:** إخفاء الترميزات المهجورة أو غير المتعلقة بالفيديو، وضبط الأوامر التلقائية لـ `prores` / `prores_ks` / `prores_aw` و `dnxhd` (`dnxhr_hq`) و `ffv1` وترميزات `Vulkan GPU` (`h264_vulkan` / `hevc_vulkan` / `av1_vulkan`).
* **تحذيرات صريحة لعمق الألوان (`10-bit / 12-bit`):** إظهار تنبيه واضح دون تغيير اختيار المستخدم خفيةً عند اختيار `10-bit` مع `h264_vulkan` أو `12-bit` مع ترميزات كرت الشاشة و `libsvtav1`.
* **ترقية شاملة لنسخة Flatpak (`FFmpeg` الكاملة + `Intel QSV` + `VAAPI` + معاينة `4K`):** دمج حزمة `FFmpeg GPL` الكاملة مع مكتبة `Intel oneVPL 26.4.3` وإضافة `VAAPI.Intel` لتشغيل `h264_qsv` و `hevc_qsv` و `av1_qsv` و `VAAPI` ومعاينة ملفات `4K` الكبيرة فوراً داخل Flatpak.

</div>
