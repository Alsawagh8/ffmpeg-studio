## What's New in v0.5.8

- **Complete Images Studio Restoration & Workflow Polish:**
  - **Batch Folder Conversion (`Batch`):** Selecting a folder loads up to 5 preview thumbnails across the sequence, updates the live `Final Command`, and runs/cancels cleanly from the main bottom **Start Encoding / Cancel** bar.
  - **Merge Images / Frames into Video:** Dedicated GPU encoder selector (`VAAPI`, `NVENC`, `Intel QSV`, `Vulkan`, `AMD AMF`, `CPU`) with prominent red visual highlight warning when no output folder is selected.
- **Smart Hardware Acceleration & High-VRAM Utilization:**
  - **CPU Encode + Hardware Decode Assist:** Automatically pairs CPU encoders (`libx265`, `libx264`, `libsvtav1`) with Intel QSV / VAAPI hardware decoding when no CPU filters are active.
  - **Zero-Copy Discrete GPU Pipeline:** Prioritizes discrete GPUs (`AMD` / `NVIDIA`) for `VAAPI` and `NVENC` with full VRAM decode+encode and deep lookahead/async queues (`-async_depth 4`, `-rc-lookahead 32`, AMD AMF `-preanalysis 1`).
  - **Intel QSV `4:4:4` (`8-bit` & `10-bit`) Support:** Automatically selects CQP (`-q:v`) and `yuv444p` / `yuv444p10le` for `hevc_qsv` `rext` `4:4:4` encoding.
- **Smart RAM & Temp Cleanup:** Automatic cleanup of stale `/tmp` preview artifacts and RAM-aware muxing/thread queue sizing.
- **Unified Completion Status:** Consistent `✅` completion indicators across English and Arabic interfaces.

---

<div dir="rtl">

## ما الجديد في الإصدار v0.5.8

- **استعادة وتحسين أدوات استوديو الصور بالكامل:**
  - **تحويل مجلد صور كامل (Batch):** يعرض عند اختيار المجلد حتى 5 صور معاينة من أول وآخر الفريمات مع تحديث الأمر النهائي، ويبدأ التحويل ويتوقف من أزرار **بدء التحويل / إيقاف** في الشريط السفلي.
  - **دمج الصور والفريمات إلى فيديو:** قائمة اختيار كرت الشاشة (`VAAPI`، `NVENC`، `Intel QSV`، `Vulkan`، `AMD AMF`، `CPU`) مع إضاءة حمراء واضحة لزر مجلد الإخراج عند التحذير.
- **تسريع عتادي ذكي واستغلال ذاكرة كروت الشاشة (`VRAM`):**
  - **مساعدة فك التشفير العتادي للمعالج:** ربط ترميز المعالج (`libx265`، `libx264`، `libsvtav1`) بفك التشفير العتادي (`Intel QSV` / `VAAPI`) تلقائياً لتخفيف الحمل.
  - **المسار المباشر داخل ذاكرة الكرت الخارجي (`Zero-Copy`):** توجيه `VAAPI` و `NVENC` تلقائياً للكرت الخارجي مع طوابير إطارات مسبقة (`-async_depth 4` و `-rc-lookahead 32` و `-preanalysis 1` لكروت AMD).
  - **دعم `4:4:4` (`8-bit` و `10-bit`) على `Intel QSV`:** ضبط تلقائي لـ `hevc_qsv` في وضع `4:4:4` دون أخطاء.
- **إدارة ذكية للرام والملفات المؤقتة:** تنظيف تلقائي لبقايا المعاينات المؤقتة وضبط طوابير الذاكرة حسب حجم الرام في الجهاز.
- **توحيد رسائل الإنجاز:** توحيد رمز النجاح `✅` في الواجهتين العربية والإنجليزية.

</div>

---

## What's New in v0.5.7

- **Pro Audio Tab:** Priority-sorted codecs (`AAC`, `AC3`, `EAC3`, `FLAC`, `MP3`, `Opus`, `PCM 16/24/32-bit` with descriptions) while keeping all encoders accessible.
- **Presets + Custom Options:** Quick presets and **Custom** inputs for Bitrate (`96k`–`768k`), Channels (`Mono`, `Stereo`, `2.1`, `5.1`, `7.1`), Sample Rate, Volume (`dB`), and Smart Loudness Normalization (`loudnorm`).
- **Smart Compatibility Warnings:** Real-time alerts for unsupported Container + Audio Codec combinations or hardware/FFmpeg encoder issues.
- **True OLED Dark Mode (`#000000`):** Pitch-black canvas and header bar in Dark Mode while preserving crisp frames and cards.
- **Responsive Split-Screen & Dropdown Polish:** Compact closed dropdowns so the window and close button (`X`) fit cleanly in half-screen split mode, wide opened menus without truncation, and AppImage About logo fix.

---

<div dir="rtl">

## ما الجديد في الإصدار v0.5.7

- **تطوير تبويب الصوت:** ترتيب ذكي للترميزات المشهورة ثم ترميزات **PCM** غير المضغوطة (`16/24/32-bit`) مع شرح واضح لكل ترميز وإبقاء جميع الترميزات ظاهرة.
- **خيارات جاهزة + مخصص (Custom):** قوائم سريعة مع خيار مخصص لمعدل البت (حتى `768k` للصوت المحيطي)، القنوات (`2.1`، `5.1`، `7.1`)، تردد العينات، مستوى الصوت (`dB`)، وتطبيع الصوت الذكي (`loudnorm`).
- **تنبيهات التوافق والعتاد:** فحص فوري يحذّرك قبل التصدير عند تعارض صيغة الملف مع الترميز أو عدم دعم العتاد للترميز المختار.
- **وضع OLED الأسود الحقيقي (`#000000`):** خلفية سوداء بالكامل في الوضع الداكن مع الحفاظ على الإطارات والبطاقات بوضوح عالٍ.
- **تحسين تقسيم الشاشة والقوائم:** إبقاء زر الإغلاق (`X`) وجميع الأزرار ظاهرة عند تقسيم الشاشة، مع قوائم عريضة واضحة وإصلاح أيقونة البرنامج في نسخة `AppImage`.

</div>
