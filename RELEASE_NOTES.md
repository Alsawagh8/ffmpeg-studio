## What's New in v0.5.4

* **Smoother GPU Video Conversion with Filters & 10-bit Mode:** Fixed an issue where hardware-accelerated conversion (`Vulkan Video`) could stop when combined with video filters (such as denoising, resizing, or color adjustments) or 10-bit color mode. The app now automatically picks the best compatible settings for your graphics card so conversions run smoothly without errors.
* **Clean Automatic Updates Across All Platforms:** Whenever you install or open a new version on Windows or Linux (`Flatpak`, `AppImage`, `Arch`), FFmpeg Studio now automatically removes leftover temporary files and old cache from previous versions for a clean, trouble-free upgrade.

---

<div dir="rtl" align="right">

## ما الجديد في الإصدار v0.5.4

* **تحويل أسرع وأكثر استقراراً بكرت الشاشة (`Vulkan`) مع الفلاتر والألوان العالية (`10-bit`):** تم حل مشكلة كانت تؤدي إلى توقف التحويل عند استخدام تسريع كرت الشاشة مع فلاتر الفيديو (مثل تنقية الصورة أو تغيير الأبعاد أو تحسين الألوان) أو وضع 10-بت. أصبح البرنامج الآن يضبط الإعدادات المتوافقة مع كرت شاشتك تلقائياً لتعمل بسلاسة دون أخطاء.
* **تحديث نظيف وتلقائي على جميع الأنظمة:** عند تثبيت أو تشغيل أي إصدار جديد على ويندوز أو لينكس (`Flatpak` / `AppImage`)، يقوم البرنامج تلقائياً بمسح الملفات المؤقتة والكاش القديم من الإصدار السابق ليبدأ الإصدار الجديد بنظافة تامة.

</div>
