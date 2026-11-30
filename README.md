<p align="center">
  <img src="assets/ffmpeg-studio.svg" width="100" alt="FFmpeg Studio Logo">
</p>

<h1 align="center">🎬 FFmpeg Studio</h1>

<p align="center">
  <strong>Complete cross-platform desktop GUI for FFmpeg built with Rust and GTK4/Libadwaita</strong><br>
  Exposing FFmpeg's full encoders, filters, and CLI flags visually with live command preview, <code>ffprobe</code> media inspection, video thumbnails, and custom output paths.
</p>

<p align="center">
  <a href="https://://github.comAlsawagh8/ffmpeg-studio/releases/latest">
    <img src="https://img.shields.io/github/v/release/Alsawagh8/ffmpeg-studio?style=for-the-badge&color=3584e4" alt="Latest Release">
  </a>
  <a href="https://://github.comAlsawagh8/ffmpeg-studio/blob/main/LICENSE">
    <img src="https://img.shields.io/badge/License-GPL--3.0-green?style=for-the-badge" alt="License">
  </a>
  <img src="https://img.shields.io/badge/Platform-Linux%20%7C%20Windows-blueviolet?style=for-the-badge" alt="Platform">
</p>

<p align="center">
  <img src="assets/screenshot.png" width="820" alt="FFmpeg Studio Screenshot">
</p>
## 🎥 Video Demo


https://github.com/user-attachments/assets/cc991585-9983-4df9-ade5-737e93852f4b


---

## ✨ Key Highlights

- **🎛️ Full FFmpeg Power, Visually Exposed:** Dynamically probes your local `ffmpeg` installation in parallel (with persistent disk caching for instant startup) to surface all available video/audio encoders, muxers/formats, and filters.
- **⚡ Hardware Acceleration Auto-Detection:** Automatically tests and prioritizes working GPU encoders (`VAAPI`, `AMF`, `NVENC`, `QuickSync`, `VideoToolbox`) right at the top of the list.
- **🖥️ Live Editable CLI Preview:** Every option updates the exact `ffmpeg` command in real time—inspect, copy, or manually tweak any flag before running.
- **🔍 Built-in `ffprobe` Inspection & Thumbnails:** Instantly view stream codecs, resolution, frame rate, color metadata, duration, and generated video preview thumbnails upon selecting or dropping a file.
- **🎨 Smart Presets & Color Workflows:** Context-aware encoder presets (`0–13` for `libsvtav1`, `p1–p7` for `nvenc`, `ultrafast–veryslow` for `x264/x265`) plus quick presets for `zscale` upscaling, `BT.709`, `BT.2020`, and `HDR10 (PQ)` with automatic 10-bit validation.
- **💬 Subtitle & Custom Output Control:** Inspect/select internal subtitle tracks, burn in or mux external `.ass`/`.srt` subtitles, and customize output paths or automatic naming (`Name(1).ext`).
- **📖 Integrated CLI Help (`ffmpeg -h`):** Inspect the exact supported flags and parameters for any encoder, muxer, or filter right inside the app.

---

## 📦 Download & Install

Grab prebuilt packages for **Windows** and **Linux** from the [**Releases Page**](https://://github.comAlsawagh8/ffmpeg-studio/releases/latest):

| Platform | Package | Notes |
| :--- | :--- | :--- |
| **Windows (x64)** | `FFmpeg-Studio-Setup.exe` / `Portable.zip` | Bundled with FFmpeg & GTK4 runtime |
| **Linux (Universal)** | `.flatpak` | Self-contained bundle with FFmpeg included |
| **Linux (Portable)** | `.AppImage` | `chmod +x FFmpeg_Studio-*.AppImage && ./FFmpeg_Studio-*.AppImage` |

---

## 🛠️ Build from Source

### Arch Linux
```bash
sudo pacman -S --needed rustup base-devel pkgconf gtk4 libadwaita ffmpeg
rustup default stable
git clone https://github.com/Alsawagh8/ffmpeg-studio
cd ffmpeg-studio
cargo build --release
./target/release/ffmpeg-gui
```

### Ubuntu / Debian
```bash
sudo apt install cargo pkg-config libgtk-4-dev libadwaita-1-dev ffmpeg
git clone https://github.com/Alsawagh8/ffmpeg-studio
cd ffmpeg-studio
cargo build --release
```

### Fedora
```bash
sudo dnf install cargo pkgconf gtk4-devel libadwaita-devel ffmpeg
git clone https://github.com/Alsawagh8/ffmpeg-studio
cd ffmpeg-studio
cargo build --release
```

---

<div dir="rtl" align="right">

## 🎬 نظرة عامة باللغة العربية

تطبيق <bdi dir="ltr">**FFmpeg Studio**</bdi> هو واجهة رسومية شاملة وسريعة لأداة <bdi dir="ltr">**FFmpeg**</bdi> نفسها، مبني بلغة <bdi dir="ltr">**Rust**</bdi> ومكتبتي <bdi dir="ltr">**GTK4**</bdi> و <bdi dir="ltr">**Libadwaita**</bdi> ليعمل بأداء أصيل على أنظمة <bdi dir="ltr">**Linux**</bdi> و <bdi dir="ltr">**Windows**</bdi>.

يضع البرنامج بين يديك جميع ترميزات وصيغ وفلاتر ووسائط <bdi dir="ltr">`ffmpeg`</bdi> الحقيقية كخيارات مرئية بنقرة زر، مع معاينة حية وقابلة للتعديل للأمر النهائي، وفحص تفاصيل الملفات عبر <bdi dir="ltr">`ffprobe`</bdi> مع صور معاينة الفيديو، وتسريع كروت الشاشة تلقائياً، وإدارة مسارات الترجمة، وتخصيص مسار الإخراج.

### ✨ أبرز المميزات

* **واجهة كاملة لأداة <bdi dir="ltr">FFmpeg</bdi> نفسها:** قراءة ديناميكية متوازية (مع تخزين مؤقت للإقلاع الفوري) لجميع الترميزات والصيغ والفلاتر المثبتة في النظام.
* **اكتشاف تلقائي لتسريع كرت الشاشة:** فحص وترتيب ترميزات العتاد العاملة (<bdi dir="ltr">`VAAPI`</bdi>، <bdi dir="ltr">`AMF`</bdi>، <bdi dir="ltr">`NVENC`</bdi>، <bdi dir="ltr">`QuickSync`</bdi>) في أعلى القائمة تلقائياً.
* **معاينة حية للأمر النهائي (<bdi dir="ltr">Final Command</bdi>):** عرض أمر <bdi dir="ltr">`ffmpeg`</bdi> الدقيق لحظة بلحظة مع إمكانية نسخه أو تعديله يدوياً قبل التنفيذ.
* **فحص <bdi dir="ltr">`ffprobe`</bdi> وصور معاينة الفيديو:** عرض تفاصيل الصوت والصورة والترجمات والمدة مع لقطات مصغرة للمعاينة فور اختيار الملف أو سحبه وإفلاته.
* **تخصيص مسار الإخراج والترجمات:** اختيار مسار الحفظ يدوياً أو التسمية التلقائية، وإدارة مسارات الترجمة الداخلية والخارجية، وقوالب <bdi dir="ltr">`zscale`</bdi> و <bdi dir="ltr">`BT.2020`</bdi> و <bdi dir="ltr">`HDR10`</bdi>.

</div>

---

## 🤝 Credits & Acknowledgments

This project was developed through **AI-assisted engineering**, combining Artificial Intelligence for Rust and GTK4/Libadwaita implementation with human direction, architecture, and real-world testing across Linux and Windows.

## 📄 License

Distributed under the **GPL-3.0 License**.
