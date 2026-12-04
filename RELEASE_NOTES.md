## What's New in v0.5.4

* **Vulkan Video + Filters & 10-bit Fix (`h264_vulkan` / `hevc_vulkan` / `av1_vulkan`):** Merged `-vf` and `-filter:v` chains into a single unified filtergraph with `format=...,hwupload` guaranteed at the very end, added `-init_hw_device vulkan` and `-filter_hw_device` in execution mode, and added automatic runtime probing of 10-bit `p010` Vulkan support with seamless `nv12` fallback.
* **Automatic Version-Upgrade & Cache Cleanup (All Platforms):**
  * **Built-in Cross-Platform Cleanup (`Windows`, `Flatpak`, `AppImage`, `Linux`):** On first launch of any new version, FFmpeg Studio automatically removes stale capability caches and temporary preview/concat files from previous versions before probing fresh capabilities.
  * **Windows Installer (`Inno Setup`):** Automatically closes any running older instance and wipes the previous installation folder plus `%LOCALAPPDATA%` and `%TEMP%` cache files before installing the new build.

---

<div dir="rtl" align="right">

## ما الجديد في الإصدار v0.5.4

* **إصلاح ترميز Vulkan Video مع الفلاتر ووضع 10-بت (`h264_vulkan` / `hevc_vulkan` / `av1_vulkan`):** دمج خيارات `-vf` و `-filter:v` في سلسلة واحدة متكاملة مع ضمان وضع `format=...,hwupload` في نهايتها دائماً، وتمرير `-init_hw_device vulkan` و `-filter_hw_device` أثناء التشغيل الفعلي، وفحص دعم 10-بت (`p010`) تلقائياً مع العودة السلسة إلى `nv12` عند الحاجة.
* **المسح التلقائي للإصدار السابق والكاش عند التحديث (جميع المنصات):**
  * **تنظيف مدمج لجميع النسخ (`Windows`, `Flatpak`, `AppImage`, `Linux`):** عند أول تشغيل لأي إصدار جديد، يمسح البرنامج تلقائياً ملفات الكاش والملفات المؤقتة المتبقية من الإصدار السابق ويبني كاشاً جديداً نظيفاً.
  * **مثبّت ويندوز (`Inno Setup`):** يغلق أي نسخة قديمة مفتوحة ويمسح مجلد الإصدار السابق وجميع ملفات الكاش في `%LOCALAPPDATA%` و `%TEMP%` قبل تثبيت التحديث الجديد.

</div>
