## 🇺🇸 What's New in v0.5.0

* **Video Decompress & Smart Re-Compress Presets (`🗜️ Video Tab`):** One-click presets for lossless/editing intermediates (**Lossless FFV1**, **Ultra-Fast UTVideo**, **Apple ProRes 422 HQ**, **Avid DNxHR HQ**) as well as smart size-reduction presets (**Balanced HEVC CRF 22**, **Compact AV1 CRF 26**, **Strong HEVC CRF 28**, **Web H.264 CRF 30 + 1080p**).
* **Extract Video Frames (`📸 Video Tab`):** Extract a single frame at a timestamp, 1 frame every N seconds, or automatic scene-change keyframes (`-fps_mode vfr`) into `JPEG`, `PNG`, `WebP`, or `AVIF` with resolution presets (`1080p`, `720p`, `Original`), GPU decoding (`-hwaccel auto`), quiet background CPU priority, and pre-cached XDG thumbnails.
* **Vulkan Video & Intel QuickSync VP9 (`vp9_qsv`) Fixes:** Excluded host GPU/Vulkan/DRM libraries from the AppImage bundle so `h264_vulkan`, `hevc_vulkan`, and `av1_vulkan` work natively across Linux distros, and enabled Low-Power VDENC (`-low_power 1`) + CQP quality (`-q:v`) for `vp9_qsv`.
* **Curated Video Codec Dropdown & Transparent Color-Depth Warnings (`10-bit / 12-bit`):** Filtered out obsolete/non-video codecs and added explicit warnings when selecting `10-bit` with `h264_vulkan` (8-bit only) or `12-bit` with GPU encoders / `libsvtav1` (up to 10-bit only).
* **Full Flatpak Hardware Acceleration (`FFmpeg GPL` + `Intel oneVPL 26.4.3 QSV` + `VAAPI`):** Bundled complete FFmpeg + Intel QSV runtime inside Flatpak with instant 4K large-file previews.

---

<div dir="rtl" align="right">

## 🇸🇦 ما الجديد في الإصدار v0.5.0

* **قوالب فك الضغط الوسيط وإعادة ضغط الفيديو (`🗜️ تبويب الفيديو`):** قوالب بنقرة واحدة لتحويل الفيديو إلى صيغ وسيطة بدون فقدان جودة أو للمونتاج (**Lossless FFV1** للأرشفة والمونتاج، و **Ultra-Fast UTVideo**، و **Apple ProRes 422 HQ**، و **Avid DNxHR HQ**) بالإضافة إلى قوالب إعادة الضغط وتقليص الحجم الذكية (**HEVC CRF 22**، و **AV1 CRF 26**، و **HEVC CRF 28**، و **H.264 CRF 30 + 1080p**).
* **استخراج صور من الفيديو (`📸 تبويب الفيديو`):** استخراج لقطة واحدة عند وقت محدد، أو لقطة كل X ثانية، أو لقطات تغيّر المشهد تلقائياً (`-fps_mode vfr`) بصيغ `JPEG` و `PNG` و `WebP` و `AVIF` مع خيارات الأبعاد (`1080p / 720p / أصلية`)، وفك التشفير عبر كرت الشاشة (`-hwaccel auto`)، وتوليد مصغّرات XDG مسبقاً لتصفح المجلد فوراً.
* **دعم Vulkan Video في AppImage وإصلاح Intel QuickSync VP9 (`vp9_qsv`):** استثناء مكتبات تعريفات كرت الشاشة من حزمة AppImage لتعمل ترميزات `h264_vulkan` و `hevc_vulkan` و `av1_vulkan` بكفاءة على جميع التوزيعات، وتفعيل وضع VDENC (`-low_power 1`) وجودة CQP (`-q:v`) تلقائياً لـ `vp9_qsv`.
* **قائمة ترميزات نظيفة وتحذيرات صريحة لعمق الألوان (`10-bit / 12-bit`):** إخفاء الترميزات المهجورة وإظهار تنبيه واضح عند اختيار `10-bit` مع `h264_vulkan` أو `12-bit` مع ترميزات كرت الشاشة و `libsvtav1`.
* **ترقية شاملة لنسخة Flatpak (`FFmpeg GPL` الكاملة + `Intel oneVPL 26.4.3 QSV` + `VAAPI`):** دعم كامل لتسريع العتاد ومعاينة ملفات `4K` الكبيرة فوراً داخل Flatpak.

</div>
