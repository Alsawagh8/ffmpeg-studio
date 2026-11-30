## 🚀 What's New in v0.4.7

- **🎨 Crisp Tab Icons & AppImage Theme Fix:** Added larger symbolic icons across all navigation tabs and bundled indexed `Adwaita` symbolic icons inside the Linux `AppImage`.
- **⚡ Instant Non-Blocking File Loading:** Eliminated UI freezes when opening or dropping large MKV/MP4 files using asynchronous `ffprobe` inspection and fast 2×2 thumbnail previews.
- **🌈 Full HDR10 Mastering Metadata:** Automatically injects `SMPTE ST 2086` (`-mastering_display` & `-content_light`) metadata across both GPU and CPU encoders with 10-bit color validation.
- **🎮 Better AMD AMF & Nvidia NVENC Support:** Automatically maps AMD AMF presets to `-quality` (`speed` / `balanced` / `quality`) and Nvidia NVENC quality values to `-cq`.
- **📦 Reliable Flatpak Bundle:** Pinned `FFmpeg 7.1.1` with verified checksums for consistent sandboxed builds.

---

<div dir="rtl">

## ✨ أبرز تحسينات الإصدار v0.4.7

* **أيقونات أوضح وتجربة بصرية متكاملة:** تكبير أيقونات التبويبات لتسهيل القراءة، وتضمين حزمة أيقونات النظام المتجهة داخل نسخة `AppImage` لتظهر بنفس الوضوح في جميع التوزيعات.
* **فتح فوري للملفات الكبيرة دون أي تجمّد:** نقل عملية فحص الملفات وتوليد الصور المصغّرة إلى الخلفية لفتح الفيديوهات الضخمة بسرعة وسلاسة تامة.
* **دعم متكامل لتقنية `HDR10`:** إضافة بيانات الإضاءة والألوان القياسية تلقائياً مع التحقق من عمق الألوان `10-bit` سواء عند التحويل عبر كرت الشاشة أو المعالج.
* **تحسين التوافق مع كروت شاشة `AMD` و `Nvidia`:** ضبط إعدادات السرعة والجودة تلقائياً لتعمل بسلاسة مع مُرمّزات `AMD AMF` و `Nvidia NVENC` دون أي أخطاء.
* **استقرار بناء حزمة `Flatpak`:** تثبيت إصدار `FFmpeg 7.1.1` المدمج ببصمة تحقق موثّقة لضمان نجاح البناء التلقائي.

</div>
