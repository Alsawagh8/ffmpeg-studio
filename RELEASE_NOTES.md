## 🚀 What's New in v0.4.7

- **🎨 Crisp Tab Icons & AppImage Theme Fix:** Added larger symbolic icons across all navigation tabs and bundled indexed `Adwaita` symbolic icons inside the Linux `AppImage`.
- **⚡ Instant Non-Blocking File Loading:** Eliminated UI freezes when opening or dropping large MKV/MP4 files using asynchronous `ffprobe` inspection and fast 2×2 thumbnail previews.
- **🌈 Full HDR10 Mastering Metadata:** Automatically injects `SMPTE ST 2086` (`-mastering_display` & `-content_light`) metadata across both GPU and CPU encoders with 10-bit color validation.
- **🎮 Better AMD AMF & Nvidia NVENC Support:** Automatically maps AMD AMF presets to `-quality` (`speed` / `balanced` / `quality`) and Nvidia NVENC quality values to `-cq`.
- **📦 Reliable Flatpak Bundle:** Pinned `FFmpeg 7.1.1` with verified checksums for consistent sandboxed builds.

---

## ✨ أبرز تحسينات الإصدار v0.4.7

- **أيقونات تبويبات أوضح وإصلاح أيقونات AppImage:** تكبير أيقونات التبويبات وتضمين وفهرسة حزمة أيقونات `Adwaita` المتجهة داخل نسخة `AppImage`.
- **فتح فوري للملفات دون تجمّد:** تسريع فحص `ffprobe` وتوليد الصور المصغّرة (2×2) في الخلفية لفتح ملفات الفيديو الكبيرة بسلاسة تامة.
- **دعم كامل لبيانات HDR10:** حقن بيانات `SMPTE ST 2086` تلقائياً مع معالجة عمق الألوان `10-bit` على كرت الشاشة والمعالج.
- **تحسين دعم كروت AMD و Nvidia:** تمرير `-quality` (`speed` / `balanced` / `quality`) تلقائياً لمُرمّزات `AMD AMF` وتحويل خانة الجودة إلى `-cq` لمُرمّزات `Nvidia NVENC`.
- **استقرار حزمة Flatpak:** تثبيت نسخة `FFmpeg 7.1.1` ببصمة `SHA256` موثّقة لضمان نجاح البناء التلقائي.
