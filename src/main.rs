#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::path::PathBuf;
use adw::prelude::*;
use gtk::{
    gdk, gio, glib, Box, Button, DropDown, Entry, FileDialog, Label, Orientation, ProgressBar,
    PropertyExpression, ScrolledWindow, StringFilterMatchMode, StringList, StringObject,
    TextView,
};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const APP_ID: &str = "io.github.Alsawagh8.FfmpegStudio";

fn settings_file_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))?;
    Some(base.join("ffmpeg-studio").join("settings.conf"))
}

fn load_user_settings() -> (String, String) {
    let mut theme = "system".to_string();
    let mut lang = "auto".to_string();
    if let Some(p) = settings_file_path() {
        if let Ok(raw) = std::fs::read_to_string(p) {
            for line in raw.lines() {
                if let Some(v) = line.strip_prefix("theme=") { theme = v.trim().to_string(); }
                else if let Some(v) = line.strip_prefix("lang=") { lang = v.trim().to_string(); }
            }
        }
    }
    (theme, lang)
}

fn save_user_settings(theme: &str, lang: &str) {
    if let Some(p) = settings_file_path() {
        if let Some(parent) = p.parent() { let _ = std::fs::create_dir_all(parent); }
        let _ = std::fs::write(p, format!("theme={}
lang={}
", theme, lang));
    }
}

fn is_arabic_system() -> bool {
    let (_, lang_pref) = load_user_settings();
    if lang_pref == "ar" { return true; }
    if lang_pref == "en" { return false; }
    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(val) = std::env::var(var) {
            if val.trim().to_lowercase().starts_with("ar") { return true; }
        }
    }
    for lang in glib::language_names() {
        let l = lang.to_lowercase();
        if l.starts_with("ar") { return true; }
        if l != "c" && l != "posix" && !l.is_empty() { return false; }
    }
    false
}


fn detect_intel_vaapi_device() -> String {
    static INTEL_DEV: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    INTEL_DEV.get_or_init(|| {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            let mut names: Vec<String> = entries.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with("renderD")).collect();
            names.sort();
            for n in names {
                let v_path = format!("/sys/class/drm/{}/device/vendor", n);
                let vendor = std::fs::read_to_string(&v_path).unwrap_or_default().trim().to_lowercase();
                if vendor == "0x8086" {
                    return format!("/dev/dri/{}", n);
                }
            }
        }
        "/dev/dri/renderD128".to_string()
    }).clone()
}

fn detect_best_discrete_vaapi_device() -> String {
    static DEV: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DEV.get_or_init(|| {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            let mut names: Vec<String> = entries.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with("renderD")).collect();
            names.sort();
            let mut fallback: Option<String> = None;
            for n in names {
                let v_path = format!("/sys/class/drm/{}/device/vendor", n);
                let vendor = std::fs::read_to_string(&v_path).unwrap_or_default().trim().to_lowercase();
                let dev_node = format!("/dev/dri/{}", n);
                if vendor == "0x1002" || vendor == "0x10de" {
                    return dev_node;
                }
                if fallback.is_none() {
                    fallback = Some(dev_node);
                }
            }
            if let Some(fb) = fallback { return fb; }
        }
        "/dev/dri/renderD128".to_string()
    }).clone()
}

fn can_hw_decode_source(input: &str) -> bool {
    static CODEC_CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::OnceLock::new();
    let cache = CODEC_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let in_codec = if let Some(c) = cache.lock().ok().and_then(|g| g.get(input).cloned()) {
        c
    } else {
        let c = new_std_cmd("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name", "-of", "default=noprint_wrappers=1:nokey=1", input])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase())
            .unwrap_or_default();
        if let Ok(mut g) = cache.lock() { g.insert(input.to_string(), c.clone()); }
        c
    };
    matches!(in_codec.as_str(), "h264" | "hevc" | "av1" | "vp9" | "vp8" | "mpeg2video" | "vc1")
}

fn detect_system_ram_gb() -> u64 {
    static RAM_GB: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *RAM_GB.get_or_init(|| {
        if cfg!(target_os = "linux") {
            if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
                for line in meminfo.lines() {
                    if let Some(rest) = line.strip_prefix("MemTotal:") {
                        let kb: u64 = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        if kb > 0 {
                            return ((kb + 524_288) / 1_048_576).max(1);
                        }
                    }
                }
            }
        } else if cfg!(target_os = "windows") {
            if let Ok(out) = new_std_cmd("powershell")
                .args(["-NoProfile", "-Command", "[math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)"])
                .output()
            {
                if let Ok(gb) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                    if gb > 0 { return gb; }
                }
            }
        } else if cfg!(target_os = "macos") {
            if let Ok(out) = new_std_cmd("sysctl").args(["-n", "hw.memsize"]).output() {
                if let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                    if bytes > 0 { return (bytes / 1_073_741_824).max(1); }
                }
            }
        }
        16
    })
}

fn cleanup_ffstudio_temp_files() {
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with("ffstudio_preview_")
                    || name.starts_with("ffstudio_m2v_")
                    || name.starts_with("ffstudio_chroma_")
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

fn detect_cpu_assist_hwaccel_args(input: &str, has_qsv: bool) -> Vec<String> {
    static CODEC_CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (String, bool)>>> = std::sync::OnceLock::new();
    let cache = CODEC_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let (in_codec, is_10bit) = if let Some(v) = cache.lock().ok().and_then(|g| g.get(input).cloned()) {
        v
    } else {
        let out = new_std_cmd("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name,pix_fmt", "-of", "default=noprint_wrappers=1:nokey=1", input])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase())
            .unwrap_or_default();
        let mut lines = out.lines().map(|l| l.trim().to_string());
        let c = lines.next().unwrap_or_default();
        let pf = lines.next().unwrap_or_default();
        let ten = pf.contains("10le") || pf.contains("10be") || pf.contains("p010") || pf.contains("y210") || pf.contains("p210") || pf.contains("p410") || pf.contains("12le") || pf.contains("12be");
        if let Ok(mut g) = cache.lock() { g.insert(input.to_string(), (c.clone(), ten)); }
        (c, ten)
    };
    if !matches!(in_codec.as_str(), "h264" | "hevc" | "av1" | "vp9" | "vp8" | "mpeg2video" | "vc1") {
        return Vec::new();
    }
    let out_fmt = if is_10bit { "p010le" } else { "nv12" };
    if cfg!(target_os = "linux") {
        let mut intel_dev: Option<String> = None;
        let mut amd_dev: Option<String> = None;
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            let mut names: Vec<String> = entries.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with("renderD")).collect();
            names.sort();
            for n in names {
                let v_path = format!("/sys/class/drm/{}/device/vendor", n);
                let vendor = std::fs::read_to_string(&v_path).unwrap_or_default().trim().to_lowercase();
                let dev_node = format!("/dev/dri/{}", n);
                if vendor == "0x8086" && intel_dev.is_none() { intel_dev = Some(dev_node); }
                else if vendor == "0x1002" && amd_dev.is_none() { amd_dev = Some(dev_node); }
            }
        }
        if let Some(dev) = intel_dev {
            if has_qsv {
                return vec![
                    "-init_hw_device".into(), format!("vaapi=va:{}", dev),
                    "-init_hw_device".into(), "qsv=hw@va".into(),
                    "-hwaccel".into(), "qsv".into(),
                    "-hwaccel_output_format".into(), out_fmt.into(),
                ];
            }
            return vec![
                "-vaapi_device".into(), dev,
                "-hwaccel".into(), "vaapi".into(),
                "-hwaccel_output_format".into(), out_fmt.into(),
            ];
        }
        if let Some(dev) = amd_dev {
            return vec![
                "-vaapi_device".into(), dev,
                "-hwaccel".into(), "vaapi".into(),
                "-hwaccel_output_format".into(), out_fmt.into(),
            ];
        }
        return vec!["-hwaccel".into(), "auto".into()];
    }
    if cfg!(target_os = "windows") {
        if has_qsv {
            return vec![
                "-init_hw_device".into(), "qsv=hw".into(),
                "-hwaccel".into(), "qsv".into(),
                "-hwaccel_output_format".into(), out_fmt.into(),
            ];
        }
        return vec!["-hwaccel".into(), "auto".into()];
    }
    if cfg!(target_os = "macos") {
        return vec!["-hwaccel".into(), "videotoolbox".into()];
    }
    Vec::new()
}

fn detect_best_vulkan_device() -> String {
    static VK_DEV: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VK_DEV.get_or_init(|| {
        for idx in ["0", "1", "2"] {
            let ok = new_std_cmd("ffmpeg")
                .args([
                    "-hide_banner", "-loglevel", "error",
                    "-init_hw_device", &format!("vulkan=vk:{}", idx),
                    "-filter_hw_device", "vk",
                    "-f", "lavfi", "-i", "color=black:s=256x256:d=0.04",
                    "-vf", "format=nv12,hwupload",
                    "-c:v", "h264_vulkan", "-f", "null", "-",
                ])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if ok {
                return idx.to_string();
            }
        }
        "0".to_string()
    }).clone()
}

fn test_vulkan_hwdec_works() -> bool {
    static VK_DEC_OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *VK_DEC_OK.get_or_init(|| {
        let dev = detect_best_vulkan_device();
        let tmp = std::env::temp_dir().join("ffmpeg_studio_vk_dec_probe.mp4");
        let gen_ok = new_std_cmd("ffmpeg")
            .args([
                "-hide_banner", "-loglevel", "error", "-y",
                "-f", "lavfi", "-i", "color=black:s=256x256:d=0.04",
                "-c:v", "libx264", "-preset", "ultrafast",
                tmp.to_str().unwrap_or("/tmp/ffmpeg_studio_vk_dec_probe.mp4"),
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !gen_ok { return false; }
        let dec_ok = new_std_cmd("ffmpeg")
            .args([
                "-hide_banner", "-loglevel", "error",
                "-init_hw_device", &format!("vulkan=vk:{}", dev),
                "-hwaccel", "vulkan", "-hwaccel_output_format", "vulkan",
                "-i", tmp.to_str().unwrap_or("/tmp/ffmpeg_studio_vk_dec_probe.mp4"),
                "-f", "null", "-",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        let _ = std::fs::remove_file(&tmp);
        dec_ok
    })
}

fn has_vulkan_gpu_filter(vf: &str) -> bool {
    let low = vf.to_lowercase();
    low.contains("_vulkan") || low.contains("libplacebo")
}

fn is_known_hw_encoder(name: &str) -> bool {
    name.ends_with("_nvenc")
        || name.ends_with("_amf")
        || name.ends_with("_qsv")
        || name.ends_with("_vaapi")
        || name.ends_with("_videotoolbox")
        || matches!(name, "h264_vulkan" | "hevc_vulkan" | "av1_vulkan")
}

fn test_hw_encoder_works(name: &str) -> bool {
    if cfg!(target_os = "windows") && name.ends_with("_vulkan") { return false; }
    let mut cmd = new_std_cmd("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error"]);
    if cfg!(target_os = "linux") && name.ends_with("_vaapi") {
        cmd.args([
            "-vaapi_device", &detect_best_discrete_vaapi_device(),
            "-f", "lavfi", "-i", "color=black:s=256x256:d=0.1",
            "-vf", "format=nv12,hwupload",
            "-c:v", name, "-f", "null", "-",
        ]);
    } else if name.ends_with("_vulkan") {
        cmd.args([
            "-init_hw_device", "vulkan=vk:0", "-filter_hw_device", "vk",
            "-f", "lavfi", "-i", "color=black:s=256x256:d=0.1",
            "-vf", "format=nv12,hwupload",
            "-c:v", name, "-f", "null", "-",
        ]);
    } else if name.ends_with("_qsv") {
        if cfg!(target_os = "linux") {
            cmd.args(["-init_hw_device", &format!("vaapi=va:{}", detect_intel_vaapi_device()), "-init_hw_device", "qsv=hw@va"]);
        }
        cmd.args([
            "-f", "lavfi", "-i", "color=black:s=256x256:d=0.1",
            "-pix_fmt", "nv12",
        ]);
        if name == "vp9_qsv" { cmd.args(["-low_power", "1"]); }
        cmd.args(["-c:v", name, "-f", "null", "-"]);
    } else {
        cmd.args([
            "-f", "lavfi", "-i", "color=black:s=256x256:d=0.1",
            "-pix_fmt", "yuv420p",
            "-c:v", name, "-f", "null", "-",
        ]);
    }
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

fn test_hw_10bit_works(codec: &str) -> bool {
    let c = codec.split_whitespace().next().unwrap_or(codec).to_lowercase();
    if c.is_empty() || c == "copy" || c.starts_with("none") { return true; }
    if !is_known_hw_encoder(&c) { return !c.contains("264rgb"); }
    if c.contains("264") { return false; }
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, bool>>> = std::sync::OnceLock::new();
    let map = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(g) = map.lock() { if let Some(&res) = g.get(&c) { return res; } }
    let mut cmd = new_std_cmd("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error"]);
    if cfg!(target_os = "linux") && c.ends_with("_vaapi") {
        cmd.args(["-vaapi_device", &detect_best_discrete_vaapi_device(), "-f", "lavfi", "-i", "color=black:s=256x256:d=0.04", "-vf", "format=p010le,hwupload", "-c:v", &c, "-f", "null", "-"]);
    } else if c.ends_with("_vulkan") {
        cmd.args(["-init_hw_device", "vulkan=vk:0", "-filter_hw_device", "vk", "-f", "lavfi", "-i", "color=black:s=256x256:d=0.04", "-vf", "format=p010le,hwupload", "-c:v", &c, "-f", "null", "-"]);
    } else {
        cmd.args(["-f", "lavfi", "-i", "color=black:s=256x256:d=0.04", "-pix_fmt", "p010le", "-c:v", &c, "-f", "null", "-"]);
    }
    let ok = cmd.output().map(|o| o.status.success()).unwrap_or(false);
    if let Ok(mut g) = map.lock() { g.insert(c, ok); }
    ok
}
fn test_vulkan_10bit_works(name: &str) -> bool { test_hw_10bit_works(name) }

fn setup_compact_preset_dropdown(dd: &DropDown) {
    dd.set_enable_search(true);
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, obj| {
        if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
            let lbl = Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .max_width_chars(46)
                .build();
            item.set_child(Some(&lbl));
        }
    });
    factory.connect_bind(|_, obj| {
        if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
            if let (Some(st), Some(lbl)) = (
                item.item().and_then(|o| o.downcast::<gtk::StringObject>().ok()),
                item.child().and_then(|c| c.downcast::<Label>().ok()),
            ) {
                let full = st.string();
                let short_title = full.split(" -> ").next().unwrap_or(full.as_str());
                lbl.set_text(short_title);
                lbl.set_tooltip_text(Some(full.as_str()));
            }
        }
    });
    dd.set_factory(Some(&factory));
    dd.set_list_factory(Some(&factory));
}

fn format_hw_encoder_label(name: &str) -> String {
    let tag = if name.ends_with("_vulkan") {
        " (Vulkan GPU)"
    } else if name.ends_with("_vaapi") {
        " (AMD/Intel GPU)"
    } else if name.ends_with("_amf") {
        " (AMD GPU)"
    } else if name.ends_with("_nvenc") {
        " (NVIDIA GPU)"
    } else if name.ends_with("_qsv") {
        " (Intel QuickSync)"
    } else if name.ends_with("_videotoolbox") {
        " (Apple GPU)"
    } else {
        ""
    };
    format!("{}{}", name, tag)
}

fn probe_color_tags(path: &str) -> Vec<String> {
    let mut out_args = Vec::new();
    if let Ok(out) = new_std_cmd("ffprobe")
        .args([
            "-v", "error", "-select_streams", "v:0",
            "-show_entries", "stream=color_space,color_primaries,color_transfer",
            "-of", "default=noprint_wrappers=1", path,
        ])
        .output()
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        let mut cs = String::new();
        let mut cp = String::new();
        let mut ct = String::new();
        for line in txt.lines() {
            if let Some(v) = line.strip_prefix("color_space=") { cs = v.trim().to_string(); }
            if let Some(v) = line.strip_prefix("color_primaries=") { cp = v.trim().to_string(); }
            if let Some(v) = line.strip_prefix("color_transfer=") { ct = v.trim().to_string(); }
        }
        let valid = |v: &str| !v.is_empty() && v != "unknown" && v != "reserved";
        if valid(&cs) { out_args.extend(["-colorspace".into(), cs]); } else { out_args.extend(["-colorspace".into(), "bt709".into()]); }
        if valid(&cp) { out_args.extend(["-color_primaries".into(), cp]); } else { out_args.extend(["-color_primaries".into(), "bt709".into()]); }
        if valid(&ct) { out_args.extend(["-color_trc".into(), ct]); } else { out_args.extend(["-color_trc".into(), "bt709".into()]); }
    }
    out_args
}

fn test_hw_chroma_works(codec: &str, chroma_idx: u32) -> bool {
    if chroma_idx == 0 { return true; }
    let c = codec.split_whitespace().next().unwrap_or(codec).to_lowercase();
    if c.contains("svtav1") { return false; }
    if !is_known_hw_encoder(&c) { return true; }
    if c.ends_with("_vaapi") || c.ends_with("_amf") || c.ends_with("_vulkan") || c.ends_with("_videotoolbox") { return false; }
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, bool>>> = std::sync::OnceLock::new();
    let map = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let key = format!("{}:{}", c, chroma_idx);
    if let Ok(g) = map.lock() {
        if let Some(&res) = g.get(&key) { return res; }
    }
    let tmp_out = std::env::temp_dir().join(format!("ffstudio_chroma_{}_{}.mkv", c, chroma_idx));
    let _ = std::fs::remove_file(&tmp_out);
    let tmp_str = tmp_out.to_string_lossy().to_string();
    let prof_args: Vec<&str> = if c.contains("hevc") || c.contains("265") { vec!["-profile:v", "rext"] } else { vec![] };
    let enc_ok = if c.ends_with("_vaapi") {
        let fmt = if chroma_idx == 1 { "format=y210,hwupload" } else { "format=yuv444p,hwupload" };
        new_std_cmd("ffmpeg").args(["-y", "-hide_banner", "-loglevel", "error", "-vaapi_device", &detect_best_discrete_vaapi_device(), "-f", "lavfi", "-i", "color=black:s=256x256:d=0.04", "-vf", fmt, "-c:v", &c]).args(&prof_args).args(["-frames:v", "1", &tmp_str]).status().map(|st| st.success()).unwrap_or(false)
    } else if c.ends_with("_qsv") {
        let fmt = if chroma_idx == 1 { "format=y210le" } else { "format=yuv444p" };
        new_std_cmd("ffmpeg").args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=black:s=256x256:d=0.04", "-vf", fmt, "-c:v", &c, "-frames:v", "1", &tmp_str]).status().map(|st| st.success()).unwrap_or(false)
    } else {
        let pf = if chroma_idx == 1 { "yuv422p" } else { "yuv444p" };
        new_std_cmd("ffmpeg").args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=black:s=256x256:d=0.04", "-pix_fmt", pf, "-c:v", &c, "-frames:v", "1", &tmp_str]).status().map(|st| st.success()).unwrap_or(false)
    };
    let ok = if enc_ok {
        new_std_cmd("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=pix_fmt", "-of", "default=noprint_wrappers=1:nokey=1", &tmp_str])
            .output()
            .map(|o| {
                let pf = String::from_utf8_lossy(&o.stdout).trim().to_lowercase();
                if chroma_idx == 1 { pf.contains("422") || pf.contains("y210") || pf.contains("nv16") }
                else { pf.contains("444") }
            })
            .unwrap_or(false)
    } else {
        false
    };
    let _ = std::fs::remove_file(&tmp_out);
    if let Ok(mut g) = map.lock() { g.insert(key, ok); }
    ok
}

fn parse_trim_sec(txt: &str) -> f64 {
    let t = txt.trim();
    if t.is_empty() { return 0.0; }
    let parts: Vec<&str> = t.split(':').collect();
    match parts.len() {
        3 => parts[0].parse::<f64>().unwrap_or(0.0) * 3600.0 + parts[1].parse::<f64>().unwrap_or(0.0) * 60.0 + parts[2].parse::<f64>().unwrap_or(0.0),
        2 => parts[0].parse::<f64>().unwrap_or(0.0) * 60.0 + parts[1].parse::<f64>().unwrap_or(0.0),
        _ => t.parse::<f64>().unwrap_or(0.0),
    }
}

fn fmt_trim_ts(sec: f64) -> String {
    let s = sec.max(0.0);
    let h = (s / 3600.0).floor() as u32;
    let m = ((s % 3600.0) / 60.0).floor() as u32;
    let rem = s % 60.0;
    format!("{:02}:{:02}:{:05.2}", h, m, rem)
}

fn probe_duration_sec(path: &str) -> f64 {
    new_std_cmd("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1", path])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok())
        .unwrap_or(0.0)
}

fn is_source_10bit(path: &str) -> bool {
    static C: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, bool>>> = std::sync::OnceLock::new();
    let m = C.get_or_init(|| Default::default());
    if let Ok(g) = m.lock() { if let Some(&v) = g.get(path) { return v; } }
    let v = is_source_10bit_uncached(path);
    if let Ok(mut g) = m.lock() { g.insert(path.to_string(), v); }
    v
}
fn probe_audio_tracks(path: &str, _is_ar: bool) -> Vec<String> {
    let mut res = Vec::new();
    let Ok(o) = new_std_cmd("ffprobe").args(["-v","error","-select_streams","a","-show_entries","stream=index,codec_name,channels,sample_rate:stream_tags=language,title,handler_name","-of","default=noprint_wrappers=1",path]).output() else { return res; };
    let mut rows: Vec<std::collections::HashMap<String, String>> = Vec::new();
    let mut cur = std::collections::HashMap::new();
    for l in String::from_utf8_lossy(&o.stdout).lines() {
        if let Some((k, v)) = l.split_once('=') {
            if k == "index" {
                if !cur.is_empty() { rows.push(cur.clone()); cur.clear(); }
            }
            cur.insert(k.to_string(), v.trim().to_string());
        }
    }
    if !cur.is_empty() { rows.push(cur); }
    let lang_name = |code: &str| -> String {
        match code.to_lowercase().as_str() {
            "ara" | "ar" => "العربية (ara)".into(),
            "eng" | "en" => "English (eng)".into(),
            "fre" | "fra" | "fr" => "Français (fre)".into(),
            "spa" | "es" => "Español (spa)".into(),
            "ger" | "deu" | "de" => "Deutsch (ger)".into(),
            "ita" | "it" => "Italiano (ita)".into(),
            "rus" | "ru" => "Русский (rus)".into(),
            "jpn" | "ja" => "日本語 (jpn)".into(),
            "kor" | "ko" => "한국어 (kor)".into(),
            "tur" | "tr" => "Türkçe (tur)".into(),
            "hin" | "hi" => "हिन्दी (hin)".into(),
            "" | "und" => String::new(),
            other => other.to_uppercase(),
        }
    };
    for (i, r) in rows.iter().enumerate() {
        let cd = r.get("codec_name").map(|s| s.to_uppercase()).unwrap_or_default();
        let ch = r.get("channels").cloned().unwrap_or_default();
        let sr = r.get("sample_rate").cloned().unwrap_or_default();
        let lg = lang_name(r.get("TAG:language").map(|s| s.as_str()).unwrap_or(""));
        let ti = r.get("TAG:title").cloned().unwrap_or_default();
        let hn = r.get("TAG:handler_name").cloned().unwrap_or_default();
        let best_title = if !ti.is_empty() { ti } else if !hn.is_empty() && !hn.eq_ignore_ascii_case("SoundHandler") { hn } else { String::new() };
        let ch_lbl = match ch.as_str() { "1" => "Mono".into(), "2" => "Stereo".into(), "6" => "5.1".into(), "8" => "7.1".into(), "" => String::new(), x => format!("{}ch", x) };
        let atmos = if best_title.to_lowercase().contains("atmos") || cd == "TRUEHD" { " [Dolby Atmos]" } else { "" };
        let name_part = match (!best_title.is_empty(), !lg.is_empty()) {
            (true, true) => format!("{} — {}", best_title, lg),
            (true, false) => best_title,
            (false, true) => lg,
            (false, false) => format!("Audio #{}", i + 1),
        };
        res.push(format!("{}. {} [{} • {} • {}Hz]{}", i + 1, name_part, cd, ch_lbl, sr, atmos));
    }
    res
}
fn is_source_10bit_uncached(path: &str) -> bool {
    if let Ok(out) = new_std_cmd("ffprobe")
        .args([
            "-v", "error", "-select_streams", "v:0",
            "-show_entries", "stream=pix_fmt",
            "-of", "default=noprint_wrappers=1:nokey=1", path,
        ])
        .output()
    {
        let pf = String::from_utf8_lossy(&out.stdout).trim().to_lowercase();
        return pf.contains("10le") || pf.contains("10be") || pf.contains("p010") || pf.contains("12le") || pf.contains("p012");
    }
    false
}

struct FfmpegCapabilities {
    video_encoders: Vec<String>,
    audio_encoders: Vec<String>,
    formats: Vec<String>,
    extra_formats: Vec<String>,
    video_filters: Vec<String>,
    audio_filters: Vec<String>,
}

impl FfmpegCapabilities {
    fn cache_base_dir() -> Option<PathBuf> {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
    }

    fn cleanup_stale_version_cache() {
        let cur_ver = env!("CARGO_PKG_VERSION");
        if let Some(base) = Self::cache_base_dir() {
            let stamp = base.join("ffmpeg-studio-version.txt");
            let prev_ver = std::fs::read_to_string(&stamp).unwrap_or_default();
            if prev_ver.trim() != cur_ver {
                if let Ok(entries) = std::fs::read_dir(&base) {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        if (name.starts_with("ffmpeg-studio-caps-") || name.starts_with("ffmpeg-gui-caps-")) && name.ends_with(".cache") {
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
                if let Ok(tmp_entries) = std::fs::read_dir(std::env::temp_dir()) {
                    for e in tmp_entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with("ffmpeg_studio_") || name.starts_with("ffmpeg_gui_") || name.starts_with("ffstudio_") {
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
                let _ = std::fs::create_dir_all(&base);
                let _ = std::fs::write(&stamp, cur_ver);
            }
        }
    }

    fn cache_path() -> Option<PathBuf> {
        let base = Self::cache_base_dir()?;
        let lang = if is_arabic_system() { "ar" } else { "en" };
        Some(base.join(format!("ffmpeg-studio-caps-{}-{}.cache", env!("CARGO_PKG_VERSION"), lang)))
    }

    fn detect() -> Self {
        Self::cleanup_stale_version_cache();
        let ff_sig = new_std_cmd("ffmpeg")
            .arg("-version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|l| format!("{}|vaapi-dgpu", l.trim())))
            .unwrap_or_default();

        if let Some(cp) = Self::cache_path() {
            if let Ok(raw) = std::fs::read_to_string(&cp) {
                let mut lines = raw.lines();
                if let Some(sig) = lines.next() {
                    if !ff_sig.is_empty() && sig == ff_sig {
                        let parse_vec = |line: Option<&str>| -> Vec<String> {
                            line.unwrap_or("")
                                .split('\t')
                                .filter(|x| !x.is_empty())
                                .map(|x| x.to_string())
                                .collect()
                        };
                        let ve = parse_vec(lines.next());
                        let ae = parse_vec(lines.next());
                        let fm = parse_vec(lines.next());
                        let efm = parse_vec(lines.next());
                        let vf = parse_vec(lines.next());
                        let af = parse_vec(lines.next());
                        if ve.len() > 2 && ae.len() > 2 && !fm.is_empty() && !vf.is_empty() {
                            return Self {
                                video_encoders: ve,
                                audio_encoders: format_and_sort_audio_encoders(ae),
                                formats: fm,
                                extra_formats: efm,
                                video_filters: vf,
                                audio_filters: af,
                            };
                        }
                    }
                }
            }
        }

        let mut video_encoders = vec![
            "copy".to_string(),
            (if is_arabic_system() { "none (بدون فيديو)" } else { "none (No Video)" }).to_string(),
        ];
        let mut sw_video_encoders: Vec<String> = Vec::new();
        let mut audio_encoders = vec![
            "copy".to_string(),
            (if is_arabic_system() { "none (بدون صوت)" } else { "none (No Audio)" }).to_string(),
        ];
        let mut detected_audio_encoders: Vec<String> = Vec::new();
        let mut formats: Vec<String> = ["mp4","mkv","webm","mov","avi","mp3","m4a","flac","wav","opus","ogg"]
            .iter()
            .map(|x| x.to_string())
            .collect();
        let mut extra_formats: Vec<String> = Vec::new();
        let mut video_filters = Vec::new();
        let mut audio_filters = Vec::new();

        let (enc_out, mux_out, flt_out) = std::thread::scope(|scope| {
            let h1 = scope.spawn(|| new_std_cmd("ffmpeg").args(["-hide_banner", "-encoders"]).output().ok());
            let h2 = scope.spawn(|| new_std_cmd("ffmpeg").args(["-hide_banner", "-muxers"]).output().ok());
            let h3 = scope.spawn(|| new_std_cmd("ffmpeg").args(["-hide_banner", "-filters"]).output().ok());
            (h1.join().unwrap_or(None), h2.join().unwrap_or(None), h3.join().unwrap_or(None))
        });

        if let Some(output) = enc_out {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with('V')
                    && trimmed.len() > 8
                    && !trimmed.starts_with("V..... =")
                {
                    if let Some(name) = trimmed[7..].split_whitespace().next() {
                        let low = name.to_lowercase();
                        if low.ends_with("_v4l2m2m") || low.contains("mjpeg") { continue; }
                        if is_known_hw_encoder(name) {
                            if test_hw_encoder_works(name) { video_encoders.push(format_hw_encoder_label(name)); }
                        } else if ["libsvtav1","libaom-av1","librav1e","libx265","libkvazaar","libx264","libx264rgb","libopenh264","libvpx-vp9","libvpx","prores","prores_ks","prores_aw","dnxhd","ffv1","utvideo"].contains(&low.as_str()) {
                            sw_video_encoders.push(name.to_string());
                        }
                    }
                } else if trimmed.starts_with('A')
                    && trimmed.len() > 8
                    && !trimmed.starts_with("A..... =")
                {
                    if let Some(name) = trimmed[7..].split_whitespace().next() {
                        detected_audio_encoders.push(name.to_string());
                    }
                }
            }
            let pref_order = ["libsvtav1","libaom-av1","librav1e","libx265","libkvazaar","libx264","libx264rgb","libopenh264","libvpx-vp9","libvpx","prores","prores_ks","prores_aw","dnxhd","ffv1","utvideo"];
            sw_video_encoders.sort_by_key(|x| pref_order.iter().position(|&p| p == x.as_str()).unwrap_or(99));
            video_encoders.extend(sw_video_encoders);
            let a_pref_order = [
                "pcm_f32le", "pcm_s32le", "pcm_s24le", "pcm_s16le",
                "flac", "alac", "wavpack", "tta",
                "libopus", "opus",
                "eac3", "truehd", "dts", "dca",
                "aac", "libfdk_aac",
                "ac3",
                "libmp3lame", "mp3",
                "libvorbis", "vorbis",
            ];
            detected_audio_encoders.sort_by_key(|x| a_pref_order.iter().position(|&p| p == x.as_str()).unwrap_or(99));
            audio_encoders.extend(detected_audio_encoders); audio_encoders = format_and_sort_audio_encoders(audio_encoders);
        }

        if let Some(output) = mux_out {
            let is_ar = is_arabic_system();
            let video_fmts = ["mp4", "mkv", "webm", "mov", "avi", "ts", "m2ts", "flv", "m4v", "3gp", "3g2", "wmv", "asf", "mpg", "vob", "ogv", "mxf", "nut"];
            let audio_fmts = ["mp3", "m4a", "flac", "wav", "opus", "ogg", "aac", "ac3", "eac3", "dts", "aiff", "wv", "tta", "caf"];
            let anim_fmts  = ["gif", "webp", "apng", "avif"];
            let stdout = String::from_utf8_lossy(&output.stdout);
            let mut all_muxers: Vec<String> = Vec::new();
            for line in stdout.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("E ") && trimmed.len() > 4 {
                    if let Some(name) = trimmed[3..].split_whitespace().next() {
                        let raw = name.split(',').next().unwrap_or(name);
                        let primary_ext = if raw == "matroska" { "mkv" } else { raw };
                        if ["null","hash","framehash","crc","framecrc","uncodedframecrc","ffmetadata","mkvtimestamp_v2","streamhash"].contains(&primary_ext) {
                            continue;
                        }
                        if !all_muxers.contains(&primary_ext.to_string()) {
                            all_muxers.push(primary_ext.to_string());
                        }
                    }
                }
            }
            let has_fmt = |f: &str| {
                all_muxers.iter().any(|m| m == f || (f == "ts" && m == "mpegts") || (f == "mpg" && m == "mpeg"))
                    || formats.iter().any(|x| x == f)
            };
            let mut categorized: Vec<String> = Vec::new();
            categorized.push(if is_ar { "__HDR__1. الفيديو" } else { "__HDR__1. Video" }.to_string());
            for &f in &video_fmts {
                if has_fmt(f) { categorized.push(f.to_string()); }
            }
            categorized.push(if is_ar { "__HDR__2. الصوت" } else { "__HDR__2. Audio" }.to_string());
            for &f in &audio_fmts {
                if has_fmt(f) { categorized.push(f.to_string()); }
            }
            categorized.push(if is_ar { "__HDR__3. الصور المتحركة" } else { "__HDR__3. Animated" }.to_string());
            for &f in &anim_fmts {
                if has_fmt(f) { categorized.push(f.to_string()); }
            }
            for m in all_muxers {
                if !video_fmts.contains(&m.as_str())
                    && !audio_fmts.contains(&m.as_str())
                    && !anim_fmts.contains(&m.as_str())
                    && !extra_formats.contains(&m)
                {
                    extra_formats.push(m);
                }
            }
            if !extra_formats.is_empty() {
                categorized.push(if is_ar { "أخرى..." } else { "Other..." }.to_string());
            }
            formats = categorized;
        }

        if let Some(output) = flt_out {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                let parts: Vec<&str> = line.trim().split_whitespace().collect();
                if parts.len() >= 3 && parts[2].contains("->") {
                    let filter_name = parts[1].to_string();
                    let io_dir = parts[2];
                    if io_dir.starts_with('V') || io_dir.ends_with('V') {
                        video_filters.push(filter_name);
                    } else if io_dir.starts_with('A') || io_dir.ends_with('A') {
                        audio_filters.push(filter_name);
                    }
                }
            }
        }

        if let Some(cp) = Self::cache_path() {
            if !ff_sig.is_empty() && video_encoders.len() > 2 && !video_filters.is_empty() {
                if let Some(parent) = cp.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let data = format!(
                    "{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
                    ff_sig,
                    video_encoders.join("\t"),
                    audio_encoders.join("\t"),
                    formats.join("\t"),
                    extra_formats.join("\t"),
                    video_filters.join("\t"),
                    audio_filters.join("\t"),
                );
                let _ = std::fs::write(cp, data);
            }
        }

        Self {
            video_encoders,
            audio_encoders,
            formats,
            extra_formats,
            video_filters,
            audio_filters,
        }
    }
}

enum PresetMode {
    None,
    StandardPreset,
    SvtAv1,
    Nvenc,
    AmfQuality,
    CpuUsed,
    Rav1eSpeed,
    VaapiCompression,
    QsvPreset,
    VulkanUsage,
}

fn detect_preset_mode(codec: &str) -> PresetMode {
    let c = codec.to_lowercase();
    if c == "copy" || c.starts_with("none") || c.contains("prores") || c.contains("ffv1") || c.contains("utvideo") || c.contains("huffyuv") || c.contains("dnxhd") {
        PresetMode::None
    } else if c.contains("svtav1") {
        PresetMode::SvtAv1
    } else if c.contains("rav1e") {
        PresetMode::Rav1eSpeed

    } else if c.contains("qsv") {
        PresetMode::QsvPreset
    } else if c.contains("vaapi") {
        PresetMode::VaapiCompression
    } else if c.contains("nvenc") {
        PresetMode::Nvenc
    } else if c.ends_with("_vulkan") {
        PresetMode::VulkanUsage
    } else if c.contains("_amf") {
        PresetMode::AmfQuality
    } else if c.contains("vpx") || c.contains("aom") {
        PresetMode::CpuUsed
    } else {
        PresetMode::StandardPreset
    }
}

fn preset_options_for_mode(mode: &PresetMode) -> Vec<&'static str> {
    match mode {
        PresetMode::None => vec![(if is_arabic_system() { "غير متاح لهذا الترميز" } else { "Not available for this codec" })],
        PresetMode::StandardPreset => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }),
            "ultrafast",
            "superfast",
            "veryfast",
            "faster",
            "fast",
            "medium",
            "slow",
            "slower",
            "veryslow",
        ],
        PresetMode::SvtAv1 => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }),
            (if is_arabic_system() { "0 (أبطأ / أعلى جودة)" } else { "0 (Slowest / Best Quality)" }),
            "2",
            (if is_arabic_system() { "4 (جودة عالية)" } else { "4 (High Quality)" }),
            "5",
            (if is_arabic_system() { "6 (متوازن)" } else { "6 (Balanced)" }),
            "7",
            (if is_arabic_system() { "8 (سريع)" } else { "8 (Fast)" }),
            (if is_arabic_system() { "10 (سريع جداً)" } else { "10 (Very Fast)" }),
            "12",
            (if is_arabic_system() { "13 (الأسرع)" } else { "13 (Fastest)" }),
        ],
        PresetMode::Nvenc => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }),
            (if is_arabic_system() { "p1 (الأسرع)" } else { "p1 (Fastest)" }),
            "p2",
            "p3",
            (if is_arabic_system() { "p4 (متوازن)" } else { "p4 (Balanced)" }),
            "p5",
            "p6",
            (if is_arabic_system() { "p7 (أعلى جودة)" } else { "p7 (Best Quality)" }),
        ],
        PresetMode::VulkanUsage => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }),
            (if is_arabic_system() { "transcode (الأسرع)" } else { "transcode (Fastest)" }),
            (if is_arabic_system() { "record (متوازن)" } else { "record (Balanced)" }),
            (if is_arabic_system() { "hq (أعلى جودة)" } else { "hq (Best Quality)" }),
        ],
        PresetMode::AmfQuality => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }),
            (if is_arabic_system() { "speed (الأسرع)" } else { "speed (Fastest)" }),
            (if is_arabic_system() { "balanced (متوازن)" } else { "balanced (Balanced)" }),
            (if is_arabic_system() { "quality (أعلى جودة)" } else { "quality (Best Quality)" }),
        ],
        PresetMode::CpuUsed | PresetMode::QsvPreset => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }).into(),
            "1 (أعلى جودة / أبطأ)".into(),
            "2".into(),
            "4 (متوازن)".into(),
            "6".into(),
            "7 (الأسرع)".into(),
        ],
        PresetMode::VaapiCompression => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }).into(),
            "1 (أعلى جودة / أبطأ)".into(),
            "2".into(),
            "4 (متوازن)".into(),
            "6".into(),
            "7 (الأسرع)".into(),
        ],
        PresetMode::Rav1eSpeed => vec![
            (if is_arabic_system() { "افتراضي" } else { "Default" }),
            (if is_arabic_system() { "0 (أعلى جودة)" } else { "0 (Best Quality)" }),
            "1",
            "2",
            "3",
            (if is_arabic_system() { "4 (متوازن)" } else { "4 (Balanced)" }),
            "5",
            (if is_arabic_system() { "6 (سريع)" } else { "6 (Fast)" }),
            (if is_arabic_system() { "8 (الأسرع)" } else { "8 (Fastest)" }),
        ],

    }
}

fn parse_shell_args(cmd: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';

    for c in cmd.chars() {
        if in_quotes {
            if c == quote_char {
                in_quotes = false;
            } else {
                current.push(c);
            }
        } else if c == '"' || c == '\'' {
            in_quotes = true;
            quote_char = c;
        } else if c.is_whitespace() {
            if !current.is_empty() {
                args.push(current.clone());
                current.clear();
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

fn format_cmd_preview(args: &[String]) -> String {
    let formatted: Vec<String> = args
        .iter()
        .map(|a| {
            if a.contains(' ')
                || a.contains('[')
                || a.contains(']')
                || a.contains('(')
                || a.contains(')')
            {
                format!("\"{}\"", a)
            } else {
                a.clone()
            }
        })
        .collect();
    format!("ffmpeg {}", formatted.join(" "))
}

fn escape_sub(p: &str) -> String { p.replace('\\', "/").replace(':', "\\:").replace('\'', "\\\'") }

fn new_std_cmd<S: AsRef<std::ffi::OsStr>>(program: S) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

fn open_dir(p: &str) { let d = Path::new(p).parent().filter(|x| !x.as_os_str().is_empty()).unwrap_or(Path::new(".")); #[cfg(target_os = "windows")] let _ = new_std_cmd("explorer").arg(d).spawn(); #[cfg(target_os = "linux")] let _ = new_std_cmd("xdg-open").arg(d).spawn(); }

fn extract_video_thumbnails(video_path: &str) -> Vec<PathBuf> {
    let mut out_imgs = Vec::new();
    let dur_out = new_std_cmd("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1", video_path])
        .output();
    let dur: f64 = dur_out.ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok())
        .unwrap_or(10.0)
        .max(1.0);
    let tmp_dir = std::env::temp_dir().join("ffmpeg_studio_thumbs");
    let _ = std::fs::create_dir_all(&tmp_dir);
    let results: Vec<Option<PathBuf>> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(4);
        for (idx, pct) in [0.15, 0.35, 0.60, 0.85].iter().enumerate() {
            let ts = format!("{:.2}", dur * pct);
            let img_path = tmp_dir.join(format!("thumb_{}.jpg", idx));
            handles.push(scope.spawn(move || {
                let _ = std::fs::remove_file(&img_path);
                let st = new_std_cmd("ffmpeg")
                    .args(["-y", "-noaccurate_seek", "-skip_frame", "nokey", "-flags2", "fast", "-ss", &ts, "-i", video_path, "-threads", "1", "-an", "-sn", "-vframes", "1", "-vf", "scale=420:-2:flags=fast_bilinear,format=yuv420p", "-pix_fmt", "yuvj420p", "-q:v", "5", img_path.to_str().unwrap_or("")])
                    .status();
                if st.map(|x| x.success()).unwrap_or(false) && img_path.exists() {
                    Some(img_path)
                } else {
                    let st2 = new_std_cmd("ffmpeg")
                        .args(["-y", "-noaccurate_seek", "-ss", &ts, "-i", video_path, "-threads", "2", "-an", "-sn", "-vframes", "1", "-vf", "scale=420:-2,format=yuv420p", "-pix_fmt", "yuvj420p", "-q:v", "5", img_path.to_str().unwrap_or("")])
                        .status();
                    if st2.map(|x| x.success()).unwrap_or(false) && img_path.exists() { Some(img_path) } else { None }
                }
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap_or(None)).collect()
    });
    for p in results.into_iter().flatten() { out_imgs.push(p); }
    out_imgs
}

fn probe_sub_tracks(path: &str, is_ar: bool) -> Vec<String> {
    let mut items = if is_ar { vec!["افتراضي (FFmpeg القياسي)".into(), "كل التراكات (نسخ جميع الترجمات)".into(), "مسح الكل (-sn)".into()] } else { vec!["Default (Standard FFmpeg)".into(), "All Tracks (Copy all)".into(), "Remove All (-sn)".into()] };
    if let Ok(out) = new_std_cmd("ffprobe").args(["-v","error","-select_streams","s","-show_entries","stream=codec_name:stream_tags=language,title","-of","csv=p=0:s=|",path]).output() {
        for (i, l) in String::from_utf8_lossy(&out.stdout).lines().enumerate() { let p: Vec<&str> = l.split('|').collect(); items.push(format!("{} {}: {} {} [{}]", if is_ar {"تراك"} else {"Track"}, i, p.get(1).unwrap_or(&""), p.get(2).unwrap_or(&""), p.first().unwrap_or(&"sub"))); }
    }
    items
}
fn build_default_output_path(input: &str, ext: &str) -> String {
    let p = Path::new(input);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            return format!("{}/{}(1).{}", parent.display(), stem, ext);
        }
    }
    format!("{}(1).{}", stem, ext)
}

fn get_ffmpeg_help(topic: &str, name: &str) -> String {
    if name.is_empty() || name == "copy" || name.starts_with("none") {
        return (if is_arabic_system() { "لا توجد خيارات متقدمة إضافية لهذا الاختيار." } else { "No additional advanced options for this selection." }).to_string();
    }
    let query = format!("{}={}", topic, name);
    if let Ok(output) = new_std_cmd("ffmpeg")
        .args(["-hide_banner", "-h", &query])
        .output()
    {
        let out = String::from_utf8_lossy(&output.stdout).to_string();
        if out.trim().is_empty() {
            return String::from_utf8_lossy(&output.stderr).to_string();
        }
        return out;
    }
    (if is_arabic_system() { "تعذر جلب معلومات المساعدة من ffmpeg" } else { "Failed to retrieve help info from ffmpeg" }).to_string()
}

fn get_media_duration(path: &str) -> f64 {
    let args = [
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
        path,
    ];
    if let Ok(output) = new_std_cmd("ffprobe").args(args).output() {
        let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return s.parse::<f64>().unwrap_or(0.0);
    }
    0.0
}

fn get_media_info(path: &str) -> String {
    let entries = "format=format_name,duration,size,bit_rate:stream=codec_name,codec_type,width,height,r_frame_rate,sample_rate";
    let args = [
        "-v",
        "error",
        "-show_entries",
        entries,
        "-of",
        "default=noprint_wrappers=1",
        path,
    ];
    if let Ok(output) = new_std_cmd("ffprobe").args(args).output() {
        return String::from_utf8_lossy(&output.stdout).to_string();
    }
    (if is_arabic_system() { "تعذر قراءة معلومات الملف" } else { "Unable to read media info" }).to_string()
}

enum ProgressMsg {
    Progress(f64, String),
    Done(Result<String, String>),
}

fn main() -> glib::ExitCode {
    unsafe { std::env::set_var("LC_NUMERIC", "C"); }
    #[cfg(target_os = "windows")]
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let fc_path = dir.join("etc").join("fonts");
            let fc_file = fc_path.join("fonts.conf");
            if fc_file.exists() {
                unsafe {
                    std::env::set_var("FONTCONFIG_PATH", &fc_path);
                    std::env::set_var("FONTCONFIG_FILE", &fc_file);
                }
            }
        }
    }
    {
        let hicolor_dir = glib::user_data_dir().join("icons/hicolor");
        let apps_dir = hicolor_dir.join("scalable/apps");
        let _ = std::fs::create_dir_all(&apps_dir);
        let idx_dst = hicolor_dir.join("index.theme");
        if !idx_dst.exists() {
            let _ = std::fs::copy("/usr/share/icons/hicolor/index.theme", &idx_dst);
        }
        let svg_bytes = include_bytes!("../assets/ffmpeg-studio.svg");
        let _ = std::fs::write(apps_dir.join("io.github.Alsawagh8.FfmpegStudio.svg"), svg_bytes);
        if let Some(d) = gdk::Display::default() { gtk::IconTheme::for_display(&d).add_search_path(&glib::user_data_dir().join("icons")); }
    }
    cleanup_ffstudio_temp_files();
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run()
}

fn make_section_heading(icon_name: &str, text: &str) -> Box {
    let hbox = Box::builder().orientation(Orientation::Horizontal).spacing(8).halign(gtk::Align::Start).build();
    let img = gtk::Image::builder().icon_name(icon_name).pixel_size(20).build();
    let lbl = Label::builder().label(text).xalign(0.0).build();
    lbl.add_css_class("heading");
    hbox.append(&img);
    hbox.append(&lbl);
    hbox
}

fn make_scissors_btn(text: &str) -> Button {
    let w = 16usize;
    let mut buf = vec![0u8; w * w * 4];
    let mut plot = |x: i32, y: i32| {
        if x >= 0 && x < 16 && y >= 0 && y < 16 {
            let i = (y as usize * w + x as usize) * 4;
            buf[i] = 53; buf[i + 1] = 132; buf[i + 2] = 228; buf[i + 3] = 255;
        }
    };
    for &(cx, cy) in &[(4, 4), (4, 11)] {
        for &(dx, dy) in &[(-2,-1),(-2,0),(-2,1),(2,-1),(2,0),(2,1),(-1,-2),(0,-2),(1,-2),(-1,2),(0,2),(1,2)] {
            plot(cx + dx, cy + dy);
        }
    }
    let mut line = |mut x0: i32, mut y0: i32, x1: i32, y1: i32| {
        let dx = (x1 - x0).abs(); let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs(); let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            plot(x0, y0); plot(x0, y0 + 1);
            if x0 == x1 && y0 == y1 { break; }
            let e2 = 2 * err;
            if e2 >= dy { err += dy; x0 += sx; }
            if e2 <= dx { err += dx; y0 += sy; }
        }
    };
    line(6, 5, 14, 12);
    line(6, 10, 14, 3);
    let tex = gtk::gdk::MemoryTexture::new(16, 16, gtk::gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from(&buf), 16 * 4);
    let b = Button::new();
    let hbox = Box::builder().orientation(Orientation::Horizontal).spacing(6).halign(gtk::Align::Center).build();
    let img = gtk::Image::from_paintable(Some(&tex));
    img.set_pixel_size(16);
    hbox.append(&img);
    hbox.append(&Label::new(Some(text)));
    b.set_child(Some(&hbox));
    b
}

fn make_icon_btn(icon_name: &str, text: &str) -> Button {
    let b = Button::new();
    let hbox = Box::builder().orientation(Orientation::Horizontal).spacing(6).halign(gtk::Align::Center).build();
    hbox.append(&gtk::Image::from_icon_name(icon_name));
    hbox.append(&Label::new(Some(text)));
    b.set_child(Some(&hbox));
    b
}
fn set_icon_btn_text(b: &Button, icon_name: &str, text: &str) {
    let hbox = Box::builder().orientation(Orientation::Horizontal).spacing(6).halign(gtk::Align::Start).build();
    hbox.append(&gtk::Image::from_icon_name(icon_name));
    hbox.append(&Label::new(Some(text)));
    b.set_child(Some(&hbox));
}

fn format_and_sort_audio_encoders(raw_list: Vec<String>) -> Vec<String> {
    let is_ar = is_arabic_system();
    let mut head = Vec::new();
    let mut others = Vec::new();
    for item in raw_list {
        let base = item.split(" (").next().unwrap_or(&item).trim().to_string();
        if base.is_empty() { continue; }
        if base == "copy" {
            if !head.iter().any(|x| x == "copy") { head.insert(0, "copy".to_string()); }
        } else if base == "none" {
            let nl = if is_ar { "none (بدون صوت)" } else { "none (No Audio)" }.to_string();
            if !head.iter().any(|x| x.starts_with("none")) { head.push(nl); }
        } else {
            let cb = if base == "opus" { "libopus".to_string() } else { base };
            if !others.contains(&cb) { others.push(cb); }
        }
    }
    let order = [
        "aac", "libfdk_aac", "ac3", "eac3", "flac", "libmp3lame", "mp3",
        "libopus", "opus", "alac", "libvorbis", "vorbis",
        "pcm_f32le", "pcm_s32le", "pcm_s24le", "pcm_s16le",
    ];
    others.sort_by_key(|x| order.iter().position(|&p| p == x.as_str()).unwrap_or(99));
    let fmt: Vec<String> = others.into_iter().map(|n| {
        let d = match n.as_str() {
            "pcm_f32le" => Some(if is_ar { "PCM 32-bit Float — أعلى جودة استوديو غير مضغوط" } else { "PCM 32-bit Float — Uncompressed Studio" }),
            "pcm_s32le" => Some(if is_ar { "PCM 32-bit — صوت استوديو غير مضغوط" } else { "PCM 32-bit — Uncompressed Studio" }),
            "pcm_s24le" => Some(if is_ar { "PCM 24-bit — صوت احترافي غير مضغوط" } else { "PCM 24-bit — Uncompressed Pro" }),
            "pcm_s16le" => Some(if is_ar { "PCM 16-bit — صوت CD غير مضغوط" } else { "PCM 16-bit — Uncompressed CD" }),
            "flac" => Some(if is_ar { "Lossless — ضغط بدون فقدان جودة" } else { "Lossless — No Quality Loss" }),
            "alac" => Some(if is_ar { "Apple Lossless — بدون فقدان جودة" } else { "Apple Lossless — Lossless" }),
            "libopus" | "opus" => Some(if is_ar { "Opus — أعلى كفاءة صوتية حديثة" } else { "Opus — Modern High-Efficiency" }),
            "eac3" => Some(if is_ar { "Dolby Digital Plus — صوت محيطي عالي" } else { "Dolby Digital Plus — Surround" }),
            "aac" | "libfdk_aac" => Some(if is_ar { "AAC — الأكثر توافقاً للفيديو والأجهزة" } else { "AAC — Most Compatible" }),
            "ac3" => Some(if is_ar { "Dolby Digital — صوت محيطي قياسي" } else { "Dolby Digital — Standard Surround" }),
            "libmp3lame" | "mp3" => Some(if is_ar { "MP3 — الأكثر شيوعاً للصوتيات" } else { "MP3 — Universal Audio" }),
            "libvorbis" | "vorbis" => Some(if is_ar { "Ogg Vorbis — صوت مفتوح المصدر" } else { "Ogg Vorbis — Open Source" }),
            _ if n.starts_with("pcm_") => Some(if is_ar { "PCM غير مضغوط (WAV)" } else { "Uncompressed PCM (WAV)" }),
            _ => None,
        };
        match d { Some(txt) => format!("{} ({})", n, txt), None => n }
    }).collect();
    head.extend(fmt);
    head
}

fn check_audio_compat_msg(fmt_raw: &str, codec_raw: &str, br_idx: u32, is_ar: bool) -> Option<String> {
    let fmt = fmt_raw.split(|c: char| !c.is_alphanumeric()).find(|t| !t.is_empty()).unwrap_or("").to_lowercase();
    let codec = codec_raw.split(" (").next().unwrap_or(codec_raw).split_whitespace().next().unwrap_or("").trim().to_lowercase();
    if codec.is_empty() || codec.starts_with("none") || codec == "-an" {
        return None;
    }
    if fmt == "webm" {
        if !["libopus", "opus", "libvorbis"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الصوت (WebM): تدعم libopus (الموصى به) أو libvorbis فقط (وضع copy غير مدعوم).".to_string()
            } else {
                "⚠️ Audio (WebM): Only supports libopus (recommended) or libvorbis (copy unsupported).".to_string()
            });
        }
        return None;
    }
    if codec == "copy" {
        return None;
    }
    if fmt == "mp4" || fmt == "m4v" || fmt == "m4a" {
        if !["aac", "libfdk_aac", "libmp3lame", "mp3", "ac3", "eac3", "alac", "flac", "libopus", "opus", "dts", "dca"].contains(&codec.as_str()) {
            return Some(if is_ar {
                format!("⚠️ الصوت ({}): تدعم AAC و MP3 و AC3/EAC3 و ALAC و FLAC و Opus فقط (لا تدعم PCM أو Vorbis).", fmt.to_uppercase())
            } else {
                format!("⚠️ Audio ({}): Supports AAC, MP3, AC3/EAC3, ALAC, FLAC, and Opus only (PCM and Vorbis unsupported).", fmt.to_uppercase())
            });
        }
    } else if fmt == "mov" {
        if !(codec.starts_with("pcm_") || ["aac", "libfdk_aac", "alac", "libmp3lame", "mp3", "ac3", "eac3", "flac"].contains(&codec.as_str())) {
            return Some(if is_ar {
                "⚠️ الصوت (MOV): تدعم AAC و PCM و ALAC و MP3 و AC3 و FLAC فقط (لا تدعم Opus أو Vorbis).".to_string()
            } else {
                "⚠️ Audio (MOV): Only supports AAC, PCM, ALAC, MP3, AC3, and FLAC (Opus and Vorbis unsupported).".to_string()
            });
        }
    } else if fmt == "flv" {
        if !["aac", "libfdk_aac", "libmp3lame", "mp3", "pcm_s16le", "pcm_u8", "adpcm_swf", "nellymoser", "speex"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الصوت (FLV): تدعم AAC و MP3 و PCM فقط.".to_string()
            } else {
                "⚠️ Audio (FLV): Only supports AAC, MP3, and PCM.".to_string()
            });
        }
    } else if fmt == "ts" || fmt == "mpegts" || fmt == "m2ts" {
        if !["aac", "libfdk_aac", "ac3", "eac3", "libmp3lame", "mp3", "dts", "dca", "truehd", "mp2", "opus", "libopus", "pcm_bluray"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الصوت (TS/M2TS): تدعم AAC و AC3/EAC3 و MP3 و DTS و TrueHD و MP2 و Opus فقط.".to_string()
            } else {
                "⚠️ Audio (TS/M2TS): Supports AAC, AC3/EAC3, MP3, DTS, TrueHD, MP2, and Opus only.".to_string()
            });
        }
    } else if fmt == "mpg" || fmt == "vob" {
        if !["mp2", "libmp3lame", "mp3", "ac3", "pcm_s16be", "pcm_dvd", "dts", "dca"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الصوت (MPG/VOB): تدعم MP2 و MP3 و AC3 و PCM و DTS فقط.".to_string()
            } else {
                "⚠️ Audio (MPG/VOB): Only supports MP2, MP3, AC3, PCM, and DTS.".to_string()
            });
        }
    } else if fmt == "ogg" || fmt == "ogv" {
        if !["libvorbis", "vorbis", "libopus", "opus", "flac", "speex"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الصوت (OGG/OGV): تدعم Vorbis و Opus و FLAC و Speex فقط.".to_string()
            } else {
                "⚠️ Audio (OGG/OGV): Only supports Vorbis, Opus, FLAC, and Speex.".to_string()
            });
        }
    } else if fmt == "3gp" || fmt == "3g2" {
        if !["aac", "libfdk_aac", "libopencore_amrnb", "libvo_amrwbenc", "amr_nb", "amr_wb"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الصوت (3GP/3G2): تدعم AAC و AMR فقط.".to_string()
            } else {
                "⚠️ Audio (3GP/3G2): Only supports AAC and AMR.".to_string()
            });
        }
    } else if fmt == "wmv" || fmt == "asf" {
        if !["wmav2", "wmav1", "libmp3lame", "mp3", "aac", "libfdk_aac", "ac3", "pcm_s16le"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الصوت (WMV/ASF): تدعم WMA و MP3 و AAC و AC3 و PCM فقط.".to_string()
            } else {
                "⚠️ Audio (WMV/ASF): Only supports WMA, MP3, AAC, AC3, and PCM.".to_string()
            });
        }
    } else if fmt == "avi" {
        if !(codec.starts_with("pcm_") || ["libmp3lame", "mp3", "ac3", "eac3", "aac", "libfdk_aac", "mp2"].contains(&codec.as_str())) {
            return Some(if is_ar {
                "⚠️ الصوت (AVI): تدعم MP3 و AC3 و PCM و AAC و MP2 فقط (لا تدعم Opus أو Vorbis أو FLAC).".to_string()
            } else {
                "⚠️ Audio (AVI): Only supports MP3, AC3, PCM, AAC, and MP2 (Opus, Vorbis, FLAC unsupported).".to_string()
            });
        }
    } else if fmt == "wav" || fmt == "aiff" {
        if !codec.starts_with("pcm_") {
            return Some(if is_ar {
                format!("⚠️ الصوت ({}): مخصصة لترميزات PCM غير المضغوطة فقط (مثل pcm_s16le).", fmt.to_uppercase())
            } else {
                format!("⚠️ Audio ({}): Requires uncompressed PCM encoders only (such as pcm_s16le).", fmt.to_uppercase())
            });
        }
    } else if fmt == "flac" && codec != "flac" {
        return Some(if is_ar { "⚠️ الصوت (FLAC): تتطلب اختيار ترميز flac فقط.".to_string() } else { "⚠️ Audio (FLAC): Requires flac encoder only.".to_string() });
    } else if fmt == "mp3" && codec != "libmp3lame" && codec != "mp3" {
        return Some(if is_ar { "⚠️ الصوت (MP3): تتطلب اختيار ترميز libmp3lame فقط.".to_string() } else { "⚠️ Audio (MP3): Requires libmp3lame encoder only.".to_string() });
    } else if fmt == "opus" && codec != "libopus" && codec != "opus" {
        return Some(if is_ar { "⚠️ الصوت (Opus): تتطلب اختيار ترميز libopus فقط.".to_string() } else { "⚠️ Audio (Opus): Requires libopus encoder only.".to_string() });
    } else if fmt == "aac" && codec != "aac" && codec != "libfdk_aac" {
        return Some(if is_ar { "⚠️ الصوت (AAC): تتطلب اختيار ترميز aac أو libfdk_aac فقط.".to_string() } else { "⚠️ Audio (AAC): Requires aac or libfdk_aac only.".to_string() });
    } else if fmt == "ac3" && codec != "ac3" {
        return Some(if is_ar { "⚠️ الصوت (AC3): تتطلب اختيار ترميز ac3 فقط.".to_string() } else { "⚠️ Audio (AC3): Requires ac3 encoder only.".to_string() });
    } else if fmt == "eac3" && codec != "eac3" {
        return Some(if is_ar { "⚠️ الصوت (EAC3): تتطلب اختيار ترميز eac3 فقط.".to_string() } else { "⚠️ Audio (EAC3): Requires eac3 encoder only.".to_string() });
    } else if fmt == "dts" && codec != "dts" && codec != "dca" {
        return Some(if is_ar { "⚠️ الصوت (DTS): تتطلب اختيار ترميز dts فقط.".to_string() } else { "⚠️ Audio (DTS): Requires dts encoder only.".to_string() });
    } else if fmt == "wv" && codec != "wavpack" {
        return Some(if is_ar { "⚠️ الصوت (WV): تتطلب اختيار ترميز wavpack فقط.".to_string() } else { "⚠️ Audio (WV): Requires wavpack encoder only.".to_string() });
    } else if fmt == "tta" && codec != "tta" {
        return Some(if is_ar { "⚠️ الصوت (TTA): تتطلب اختيار ترميز tta فقط.".to_string() } else { "⚠️ Audio (TTA): Requires tta encoder only.".to_string() });
    } else if fmt == "caf" {
        if !(codec.starts_with("pcm_") || ["alac", "aac", "libfdk_aac", "libopus", "opus", "flac", "libmp3lame", "mp3"].contains(&codec.as_str())) {
            return Some(if is_ar {
                "⚠️ الصوت (CAF): تدعم PCM و ALAC و AAC و Opus و FLAC و MP3 فقط.".to_string()
            } else {
                "⚠️ Audio (CAF): Only supports PCM, ALAC, AAC, Opus, FLAC, and MP3.".to_string()
            });
        }
    }

    if codec == "ac3" && br_idx >= 9 {
        return Some(if is_ar {
            "⚠️ تنبيه معدل البت: ترميز AC3 القياسي يدعم حتى 640k كحد أقصى — اختر eac3 لمعدل بت أعلى.".to_string()
        } else {
            "⚠️ Bitrate Warning: Standard AC3 supports up to 640k max — choose eac3 for higher bitrates.".to_string()
        });
    }
    None
}

fn check_video_compat_msg(fmt_raw: &str, codec_raw: &str, is_ar: bool) -> Option<String> {
    let fmt = fmt_raw.split(|c: char| !c.is_alphanumeric()).find(|t| !t.is_empty()).unwrap_or("").to_lowercase();
    let codec = codec_raw.split(" (").next().unwrap_or(codec_raw).split_whitespace().next().unwrap_or("").trim().to_lowercase();
    if codec.is_empty() || codec.starts_with("none") || codec == "-vn" {
        return None;
    }
    if fmt == "webm" {
        let ok = ["libvpx", "libvpx-vp9", "libaom-av1", "libsvtav1", "librav1e"].contains(&codec.as_str())
            || codec.starts_with("vp8") || codec.starts_with("vp9") || codec.starts_with("av1");
        if !ok {
            return Some(if is_ar {
                "⚠️ الفيديو (WebM): تدعم VP8 و VP9 و AV1 فقط مثل libvpx-vp9 أو libsvtav1 (وضع copy غير مدعوم).".to_string()
            } else {
                "⚠️ Video (WebM): Only supports VP8, VP9, and AV1 such as libvpx-vp9 or libsvtav1 (copy unsupported).".to_string()
            });
        }
        return None;
    }
    if codec == "copy" {
        return None;
    }
    if fmt == "mp4" || fmt == "m4v" {
        let ok = ["libx264", "libx264rgb", "libx265", "libaom-av1", "libsvtav1", "librav1e", "libvpx-vp9", "mpeg4", "libxvid", "mpeg2video", "mpeg1video", "mjpeg"].contains(&codec.as_str())
            || codec.starts_with("h264") || codec.starts_with("hevc") || codec.starts_with("h265") || codec.starts_with("av1") || codec.starts_with("vp9");
        if !ok {
            return Some(if is_ar {
                format!("⚠️ الفيديو ({}): تدعم H.264 و HEVC و AV1 و VP9 و MPEG-4 فقط (لا تدعم ProRes أو FFV1 أو VP8).", fmt.to_uppercase())
            } else {
                format!("⚠️ Video ({}): Supports H.264, HEVC, AV1, VP9, and MPEG-4 only (ProRes, FFV1, VP8 unsupported).", fmt.to_uppercase())
            });
        }
    } else if fmt == "mov" {
        let ok = ["libx264", "libx264rgb", "libx265", "dnxhd", "mjpeg", "mpeg4", "libxvid", "mpeg2video", "mpeg1video", "ffv1", "utvideo", "qtrle", "rawvideo"].contains(&codec.as_str())
            || codec.starts_with("h264") || codec.starts_with("hevc") || codec.starts_with("h265") || codec.starts_with("prores");
        if !ok {
            return Some(if is_ar {
                "⚠️ الفيديو (MOV): تدعم H.264 و HEVC و ProRes و DNxHD و MJPEG و MPEG-4 و FFV1 فقط (لا تدعم VP8/VP9 أو AV1).".to_string()
            } else {
                "⚠️ Video (MOV): Supports H.264, HEVC, ProRes, DNxHD, MJPEG, MPEG-4, and FFV1 only (VP8/VP9, AV1 unsupported).".to_string()
            });
        }
    } else if fmt == "flv" {
        if !(["libx264", "flv", "flv1", "vp6f", "vp6a"].contains(&codec.as_str()) || codec.starts_with("h264")) {
            return Some(if is_ar {
                "⚠️ الفيديو (FLV): تدعم H.264 و FLV1 فقط.".to_string()
            } else {
                "⚠️ Video (FLV): Only supports H.264 and FLV1.".to_string()
            });
        }
    } else if fmt == "ts" || fmt == "mpegts" || fmt == "m2ts" {
        let ok = ["libx264", "libx265", "mpeg2video", "mpeg1video", "mpeg4", "vc1", "cavs"].contains(&codec.as_str())
            || codec.starts_with("h264") || codec.starts_with("hevc") || codec.starts_with("h265");
        if !ok {
            return Some(if is_ar {
                "⚠️ الفيديو (TS/M2TS): تدعم H.264 و HEVC و MPEG-2 و VC-1 فقط (لا تدعم VP8/VP9 أو AV1).".to_string()
            } else {
                "⚠️ Video (TS/M2TS): Supports H.264, HEVC, MPEG-2, and VC-1 only (VP8/VP9, AV1 unsupported).".to_string()
            });
        }
    } else if fmt == "mpg" || fmt == "vob" {
        if !["mpeg1video", "mpeg2video"].contains(&codec.as_str()) {
            return Some(if is_ar {
                "⚠️ الفيديو (MPG/VOB): تدعم MPEG-1 و MPEG-2 فقط.".to_string()
            } else {
                "⚠️ Video (MPG/VOB): Only supports MPEG-1 and MPEG-2.".to_string()
            });
        }
    } else if fmt == "ogv" {
        if !(["libtheora", "theora", "libvpx"].contains(&codec.as_str()) || codec.starts_with("vp8")) {
            return Some(if is_ar {
                "⚠️ الفيديو (OGV): تدعم Theora و VP8 فقط.".to_string()
            } else {
                "⚠️ Video (OGV): Only supports Theora and VP8.".to_string()
            });
        }
    } else if fmt == "3gp" || fmt == "3g2" {
        if !(["libx264", "mpeg4", "h263", "h263p"].contains(&codec.as_str()) || codec.starts_with("h264")) {
            return Some(if is_ar {
                "⚠️ الفيديو (3GP/3G2): تدعم H.264 و MPEG-4 و H.263 فقط.".to_string()
            } else {
                "⚠️ Video (3GP/3G2): Only supports H.264, MPEG-4, and H.263.".to_string()
            });
        }
    } else if fmt == "wmv" || fmt == "asf" {
        if !(["wmv2", "wmv1", "msmpeg4", "msmpeg4v2", "vc1", "mpeg4", "libx264"].contains(&codec.as_str()) || codec.starts_with("h264")) {
            return Some(if is_ar {
                "⚠️ الفيديو (WMV/ASF): تدعم WMV1/WMV2 و VC-1 و MPEG-4 و H.264 فقط.".to_string()
            } else {
                "⚠️ Video (WMV/ASF): Only supports WMV1/WMV2, VC-1, MPEG-4, and H.264.".to_string()
            });
        }
    } else if fmt == "avi" {
        let ok = ["mpeg4", "libxvid", "libx264", "mjpeg", "ffv1", "utvideo", "huffyuv", "mpeg2video", "msmpeg4", "msmpeg4v2", "rawvideo"].contains(&codec.as_str())
            || codec.starts_with("h264");
        if !ok {
            return Some(if is_ar {
                "⚠️ الفيديو (AVI): لا يُنصح بـ HEVC أو AV1 أو VP9 داخل AVI — استخدم MPEG-4 أو H.264 أو MJPEG.".to_string()
            } else {
                "⚠️ Video (AVI): HEVC, AV1, and VP9 are unsupported in AVI — use MPEG-4, H.264, or MJPEG.".to_string()
            });
        }
    } else if fmt == "gif" && codec != "gif" {
        return Some(if is_ar {
            "⚠️ الصور المتحركة (GIF): حاوية GIF تتطلب ترميز gif فقط.".to_string()
        } else {
            "⚠️ Animated (GIF): GIF format requires the gif encoder only.".to_string()
        });
    } else if fmt == "webp" && codec != "libwebp" && codec != "libwebp_anim" {
        return Some(if is_ar {
            "⚠️ الصور المتحركة (WebP): حاوية WebP تتطلب ترميز libwebp أو libwebp_anim فقط.".to_string()
        } else {
            "⚠️ Animated (WebP): WebP format requires libwebp or libwebp_anim only.".to_string()
        });
    } else if fmt == "apng" && codec != "apng" {
        return Some(if is_ar {
            "⚠️ الصور المتحركة (APNG): حاوية APNG تتطلب ترميز apng فقط.".to_string()
        } else {
            "⚠️ Animated (APNG): APNG format requires the apng encoder only.".to_string()
        });
    } else if fmt == "avif" {
        if !(["libaom-av1", "libsvtav1", "librav1e"].contains(&codec.as_str()) || codec.starts_with("av1")) {
            return Some(if is_ar {
                "⚠️ الصور المتحركة (AVIF): حاوية AVIF تتطلب ترميز AV1 فقط (مثل libsvtav1 أو libaom-av1).".to_string()
            } else {
                "⚠️ Animated (AVIF): AVIF format requires an AV1 encoder (such as libsvtav1 or libaom-av1).".to_string()
            });
        }
    }
    None
}

fn make_modern_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, list_item| {
        let item = list_item.downcast_ref::<gtk::ListItem>().unwrap();
        let vbox = Box::new(Orientation::Vertical, 2);
        vbox.set_width_request(340);
        vbox.set_margin_top(6);
        vbox.set_margin_bottom(6);
        vbox.set_margin_start(10);
        vbox.set_margin_end(10);

        let title_lbl = Label::new(None);
        title_lbl.set_halign(gtk::Align::Start);
        title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::None);
        title_lbl.add_css_class("modern-dd-title");

        let sub_lbl = Label::new(None);
        sub_lbl.set_halign(gtk::Align::Start);
        sub_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        sub_lbl.set_max_width_chars(56);
        sub_lbl.add_css_class("modern-dd-sub");
        
        vbox.append(&title_lbl);
        vbox.append(&sub_lbl);
        item.set_child(Some(&vbox));
    });
    factory.connect_bind(|_, list_item| {
        let item = list_item.downcast_ref::<gtk::ListItem>().unwrap();
        let vbox = item.child().and_downcast::<Box>().unwrap();
        let title_lbl = vbox.first_child().and_downcast::<Label>().unwrap();
        let sub_lbl = title_lbl.next_sibling().and_downcast::<Label>().unwrap();

        if let Some(obj) = item.item().and_downcast::<StringObject>() {
            let text = obj.string();
            if let Some(hdr_title) = text.strip_prefix("__HDR__") {
                title_lbl.set_markup(&format!(
                    "<span size=\"large\" weight=\"heavy\" foreground=\"#050507\" background=\"#d8dce3\">  {}  </span>",
                    glib::markup_escape_text(hdr_title)
                ));
                vbox.set_margin_top(10);
                sub_lbl.set_text("");
                sub_lbl.set_visible(false);
                item.set_selectable(false);
                return;
            }
            vbox.set_margin_top(4);
            item.set_selectable(true);
            if let Some((left, right)) = text.split_once(" -> ") {
                title_lbl.set_text(left.trim());
                sub_lbl.set_text(right.trim());
                sub_lbl.set_visible(true);
            } else if let Some((left, right)) = text.split_once(" (") {
                title_lbl.set_text(left.trim());
                sub_lbl.set_text(right.trim_end_matches(')').trim());
                sub_lbl.set_visible(true);
            } else {
                title_lbl.set_text(&text);
                sub_lbl.set_text("");
                sub_lbl.set_visible(false);
            }
        }
    });
    factory
}

fn make_compact_button_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, list_item| {
        let item = list_item.downcast_ref::<gtk::ListItem>().unwrap();
        let lbl = Label::new(None);
        lbl.set_halign(gtk::Align::Start);
        lbl.set_hexpand(true);
        lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        item.set_child(Some(&lbl));
    });
    factory.connect_bind(|_, list_item| {
        let item = list_item.downcast_ref::<gtk::ListItem>().unwrap();
        let lbl = item.child().and_downcast::<Label>().unwrap();
        if let Some(obj) = item.item().and_downcast::<StringObject>() {
            let text = obj.string();
            let short = text.split(" (").next().unwrap_or(&text).split(" -> ").next().unwrap_or(&text).trim();
            lbl.set_text(short);
        }
    });
    factory
}

fn make_dropdown(items: &[String], searchable: bool) -> DropDown {
    let refs: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
    let list = StringList::new(&refs);
    let expr = PropertyExpression::new(
        StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    );
    let dd = DropDown::new(Some(list), Some(expr));
    dd.set_factory(Some(&make_compact_button_factory()));
    dd.set_list_factory(Some(&make_modern_factory()));
    dd.set_enable_search(searchable);
    if searchable {
        dd.set_search_match_mode(StringFilterMatchMode::Substring);
    }
    dd
}

fn get_dropdown_text(dd: &DropDown, default: &str) -> String {
    dd.selected_item()
        .and_downcast::<StringObject>()
        .map(|s| s.string().to_string())
        .unwrap_or_else(|| default.to_string())
}


fn wrap_in_scroll(child: &impl IsA<gtk::Widget>) -> ScrolledWindow {
    ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(child)
        .build()
}

fn make_tab_box() -> Box {
    Box::builder()
        .orientation(Orientation::Vertical)
        .spacing(10)
        .margin_top(16)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build()
}

fn show_help_dialog(parent: &adw::ApplicationWindow, title: &str, content_text: &str) {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(
        "window.help-dialog { background-color: #181825; color: #f8f8f2; }          textview.help-text, textview.help-text text { background-color: #181825; color: #f8f8f2; font-size: 16px; line-height: 1.4; }"
    );
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let dialog = adw::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(820)
        .default_height(600)
        .css_classes(["help-dialog"])
        .build();

    let header = adw::HeaderBar::new();
    let text_view = TextView::builder()
        .editable(false)
        .monospace(true)
        .left_margin(14)
        .right_margin(14)
        .top_margin(14)
        .bottom_margin(14)
        .css_classes(["help-text"])
        .build();
    text_view.buffer().set_text(content_text);

    let scroll = ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .child(&text_view)
        .build();

    let vbox = Box::builder().orientation(Orientation::Vertical).build();
    vbox.append(&header);
    vbox.append(&scroll);

    dialog.set_content(Some(&vbox));
    dialog.present();
}


fn is_10bit_depth_selected(pix_dd: &DropDown) -> bool {
    let sel = get_dropdown_text(pix_dd, "").to_lowercase();
    sel.contains("10-bit") || sel.contains("12-bit")
}

fn build_quick_presets_box(vf_entry: &Entry, pix_dd: &DropDown) -> Box {
    let container = Box::builder().orientation(Orientation::Vertical).spacing(8).margin_bottom(8).build();
    let res_items = [
        (if is_arabic_system() { "اختر دقة جاهزة..." } else { "Select a resolution preset..." }),
        "4K UHD (3840x2160) - zscale Spline36 -> zscale=3840:2160:filter=spline36",
        "4K UHD (3840x2160) - zscale Lanczos -> zscale=3840:2160:filter=lanczos",
        "2K QHD (2560x1440) - zscale Spline36 -> zscale=2560:1440:filter=spline36",
        "1080p FullHD (1920x1080) - zscale Spline36 -> zscale=1920:1080:filter=spline36",
        "4K UHD (3840x2160) - Lanczos -> scale=3840:2160:flags=lanczos",
        "2K QHD (2560x1440) - Lanczos -> scale=2560:1440:flags=lanczos",
        "1080p FullHD (1920x1080) -> scale=1920:1080:flags=lanczos",
        "720p HD (1280x720) -> scale=1280:720:flags=lanczos",
        "تناسب تلقائي للعرض 1920 -> scale=1920:-2:flags=lanczos",
        "⚡ 4K UHD (3840x2160) - Vulkan GPU -> scale_vulkan=3840:2160:scaler=bilinear",
        "⚡ 2K QHD (2560x1440) - Vulkan GPU -> scale_vulkan=2560:1440:scaler=bilinear",
        "⚡ 1080p FullHD (1920x1080) - Vulkan GPU -> scale_vulkan=1920:1080:scaler=bilinear",
        "⚡ 720p HD (1280x720) - Vulkan GPU -> scale_vulkan=1280:720:scaler=bilinear",
        "⚡ تناسب تلقائي 1920 - Vulkan GPU -> scale_vulkan=1920:-2:scaler=bilinear",
    ];
    let color_items: Vec<&str> = if is_arabic_system() {
        vec![
            "اختر مساحة ألوان أو تحسين لوني...",
            "مساحة ألوان قياسية HD (BT.709) -> colorspace=all=bt709:iall=bt601-6-625:fast=1",
            "مساحة ألوان 4K UHD (BT.2020) -> colorspace=all=bt2020:iall=bt709:fast=1",
            "تحويل دقيق إلى BT.2020 10-bit (zscale) -> zscale=tin=bt709:pin=bt709:min=bt709:rin=tv:t=bt2020-10:p=bt2020:m=bt2020nc:r=tv",
            "تحويل إلى HDR10 القياسي (BT.2020 PQ الافتراضي) -> zscale=tin=bt709:pin=bt709:min=bt709:rin=tv:t=smpte2084:p=bt2020:m=bt2020nc:r=tv:npl=100",
            "تحويل HDR إلى SDR طبيعي -> zscale=pin=bt2020:min=bt2020nc:tin=smpte2084:t=linear:npl=100,format=gbrpf32le,tonemap=hable,zscale=p=bt709:t=bt709:m=bt709:r=tv,sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA,sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL",
            "تحويل HDR إلى SDR عبر كرت الشاشة (Vulkan libplacebo) -> libplacebo=tonemapping=hable:colorspace=bt709:color_primaries=bt709:color_trc=bt709:apply_dolbyvision=0,sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA,sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL",
            "نطاق لوني كامل (Full Range) -> scale=in_range=limited:out_range=full",
            "زيادة تشبع الألوان والتباين -> eq=contrast=1.08:saturation=1.20:brightness=0.02",
            "تعميق الأسود (Cinema Look) -> eq=gamma=0.95:contrast=1.12:saturation=1.15",
        ]
    } else {
        vec![
            "Select a color space or grading preset...",
            "Standard HD Color Space (BT.709) -> colorspace=all=bt709:iall=bt601-6-625:fast=1",
            "4K UHD Color Space (BT.2020) -> colorspace=all=bt2020:iall=bt709:fast=1",
            "Precision BT.2020 10-bit (zscale) -> zscale=tin=bt709:pin=bt709:min=bt709:rin=tv:t=bt2020-10:p=bt2020:m=bt2020nc:r=tv",
            "HDR10 Standard (BT.2020 PQ Default) -> zscale=tin=bt709:pin=bt709:min=bt709:rin=tv:t=smpte2084:p=bt2020:m=bt2020nc:r=tv:npl=100",
            "HDR to Natural SDR (Tonemap Hable) -> zscale=pin=bt2020:min=bt2020nc:tin=smpte2084:t=linear:npl=100,format=gbrpf32le,tonemap=hable,zscale=p=bt709:t=bt709:m=bt709:r=tv,sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA,sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL",
            "HDR to SDR GPU Tone Mapping (Vulkan libplacebo) -> libplacebo=tonemapping=hable:colorspace=bt709:color_primaries=bt709:color_trc=bt709:apply_dolbyvision=0,sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA,sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL",
            "Full Color Range (0-255) -> scale=in_range=limited:out_range=full",
            "Boost Saturation & Contrast -> eq=contrast=1.08:saturation=1.20:brightness=0.02",
            "Deep Blacks (Cinema Look) -> eq=gamma=0.95:contrast=1.12:saturation=1.15",
        ]
    };
    let enhance_items: Vec<&str> = if is_arabic_system() {
        vec![
            "اختر فلتر تحسين ووضوح...",
            "زيادة الحدة والوضوح (Sharpen) -> unsharp=5:5:1.0:5:5:0.0",
            "حدة فائقة للأنمي والرسوم -> unsharp=5:5:1.5:5:5:0.0",
            "إزالة التحبب والتشويش (Denoise خفيف) -> hqdn3d=1.5:1.5:6:6",
            "إزالة التشويش القوي (Denoise قوي) -> hqdn3d=4.0:3.0:6:4.5",
            "⚡ تنقية الضوضاء والتشويش (Vulkan NLMeans GPU) -> nlmeans_vulkan=s=3.0:p=7:r=15",
            "⚡ إزالة التشابك للـ TV (Vulkan BWDIF GPU) -> bwdif_vulkan=mode=send_frame:parity=auto:deint=all",
            "⚡ تدوير 90° مع عقارب الساعة (Vulkan GPU) -> transpose_vulkan=dir=clock",
        ]
    } else {
        vec![
            "Select an enhancement or sharpen filter...",
            "Boost Sharpness & Clarity (Sharpen) -> unsharp=5:5:1.0:5:5:0.0",
            "Ultra Sharpness for Anime & Cartoons -> unsharp=5:5:1.5:5:5:0.0",
            "Light Grain & Noise Reduction (Denoise Light) -> hqdn3d=1.5:1.5:6:6",
            "Strong Noise Reduction (Denoise Heavy) -> hqdn3d=4.0:3.0:6:4.5",
            "⚡ Denoise & Grain Removal (Vulkan NLMeans GPU) -> nlmeans_vulkan=s=3.0:p=7:r=15",
            "⚡ Deinterlace TV Video (Vulkan BWDIF GPU) -> bwdif_vulkan=mode=send_frame:parity=auto:deint=all",
            "⚡ Rotate 90° Clockwise (Vulkan GPU) -> transpose_vulkan=dir=clock",
        ]
    };
    for (title, items) in [
        ((if is_arabic_system() { "📐 تغيير ورفع الدقة (Resolution):" } else { "📐 Resolution & Upscaling:" }), res_items.as_slice()),
        ((if is_arabic_system() { "🎨 مساحات الألوان (Color Space):" } else { "🎨 Color Space & Grading:" }), color_items.as_slice()),
        ((if is_arabic_system() { "✨ تحسين الجودة والوضوح (Enhance):" } else { "✨ Enhancement & Denoise:" }), enhance_items.as_slice()),
    ] {
        let row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
        let dd = DropDown::new(Some(StringList::new(items)), gtk::Expression::NONE);
        let btn_fac = gtk::SignalListItemFactory::new();
        btn_fac.connect_setup(|_, obj| {
            if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
                let lbl = Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(42).build();
                item.set_child(Some(&lbl));
            }
        });
        btn_fac.connect_bind(|_, obj| {
            if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
                if let (Some(lbl), Some(str_obj)) = (item.child().and_downcast::<Label>(), item.item().and_downcast::<gtk::StringObject>()) {
                    lbl.set_text(&str_obj.string());
                }
            }
        });
        dd.set_factory(Some(&btn_fac));
        dd.set_list_factory(Some(&make_modern_factory()));
        dd.set_hexpand(true);
        let add_btn = Button::with_label((if is_arabic_system() { "+ تطبيق" } else { "+ Apply" }));
        let warn_lbl = Label::new(Some(if is_arabic_system() {
            "⚠️ يتطلب اختيار عمق الألوان 10-bit من تبويب (الفيديو) لتفعيل HDR10"
        } else {
            "⚠️ Requires 10-bit Color Depth in the Video tab to enable HDR10"
        }));
        warn_lbl.set_xalign(0.0);
        warn_lbl.add_css_class("warning");
        warn_lbl.set_visible(false);

        let update_hdr_state = {
            let dd_u = dd.clone();
            let pdd_u = pix_dd.clone();
            let btn_u = add_btn.clone();
            let w_u = warn_lbl.clone();
            move || {
                let item_str = dd_u
                    .selected_item()
                    .and_downcast::<StringObject>()
                    .map(|o| o.string().to_string())
                    .unwrap_or_default();
                let is_hdr_item = item_str.contains("smpte2084");
                if is_hdr_item {
                    let ok = is_10bit_depth_selected(&pdd_u);
                    btn_u.set_sensitive(ok);
                    dd_u.set_opacity(if ok { 1.0 } else { 0.65 });
                    w_u.set_visible(!ok);
                } else {
                    btn_u.set_sensitive(true);
                    dd_u.set_opacity(1.0);
                    w_u.set_visible(false);
                }
            }
        };
        {
            let f1 = update_hdr_state.clone();
            dd.connect_selected_notify(move |_| f1());
            let f2 = update_hdr_state.clone();
            pix_dd.connect_selected_notify(move |_| f2());
            update_hdr_state();
        }
        let (dd_c, vf_c) = (dd.clone(), vf_entry.clone());
        add_btn.connect_clicked(move |_| {
            if let Some(obj) = dd_c.selected_item().and_downcast::<StringObject>() {
                if let Some((_, cmd)) = obj.string().to_string().split_once(" -> ") {
                    let cur = vf_c.text().trim().to_string();
                    vf_c.set_text(&if cur.is_empty() { cmd.to_string() } else { format!("{},{}", cur, cmd) });
                }
            }
        });
        row.append(&dd);
        row.append(&add_btn);
        container.append(&Label::builder().label(title).xalign(0.0).build());
        container.append(&row);
        container.append(&warn_lbl);
    }
    container
}

fn build_ui(app: &adw::Application) {
    let provider = gtk::CssProvider::new();
    provider.load_from_data("
        viewswitcher button image {
            -gtk-icon-size: 20px;
        }
        .modern-dd-title {
            font-weight: 700;
            font-size: 13.5px;
            letter-spacing: 0.2px;
        }
        .modern-dd-sub {
            font-size: 12.5px;
            font-weight: 600;
            opacity: 1.0;
        }
        popover > contents {
            min-width: 280px;
        }
        viewswitcherbar button {
            min-width: 0px;
            padding-left: 2px;
            padding-right: 2px;
        }
        viewswitcherbar button label {
            font-size: 10px;
        }
        button {
            padding-left: 7px;
            padding-right: 7px;
        }
        popover.menu listview > row, popover listview > row {
            border-radius: 8px;
            margin: 2px 6px;
            padding: 2px 4px;
        }
        entry {
            border-radius: 8px;
        }
    ");
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let is_ar = is_arabic_system();
    gtk::Widget::set_default_direction(if is_ar { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr });
    let caps = FfmpegCapabilities::detect();
    let selected_file: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let selected_files: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let batch_queue: Rc<RefCell<std::collections::VecDeque<(usize, usize, String)>>> = Rc::new(RefCell::new(std::collections::VecDeque::new()));
    let running_child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));

    let view_stack = adw::ViewStack::new();
    let view_switcher = adw::ViewSwitcher::builder()
        .stack(&view_stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&view_switcher));

    let (init_theme, init_lang) = load_user_settings();
    let style_mgr = adw::StyleManager::default();
    match init_theme.as_str() {
        "dark" => style_mgr.set_color_scheme(adw::ColorScheme::ForceDark),
        "light" => style_mgr.set_color_scheme(adw::ColorScheme::ForceLight),
        _ => style_mgr.set_color_scheme(adw::ColorScheme::Default),
    }
    let oled_provider = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &oled_provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER,
        );
    }
    let apply_oled_css = {
        let op = oled_provider.clone();
        move |is_dark: bool| {
            if is_dark {
                op.load_from_data("
                    @define-color window_bg_color #000000;
                    @define-color window_fg_color #f3f4f6;
                    @define-color headerbar_bg_color #000000;
                    @define-color headerbar_backdrop_color #000000;
                    @define-color headerbar_fg_color #f3f4f6;
                    @define-color view_bg_color #0e0e12;
                    @define-color card_bg_color #141419;
                    @define-color popover_bg_color #121217;
                    @define-color dialog_bg_color #0b0b0e;

                    window.background {
                        background-color: #000000;
                    }
                    headerbar {
                        background-color: #000000;
                        border-bottom: 1px solid rgba(255, 255, 255, 0.08);
                        box-shadow: none;
                    }
                    viewswitcher button:checked {
                        background-color: #18181f;
                        border: 1px solid rgba(255, 255, 255, 0.14);
                    }
                    button.destructive-action { background-color: #c01c28; color: #ffffff; border: 1px solid #ff7b63; box-shadow: 0 0 8px rgba(255, 80, 80, 0.55); }
                    entry, dropdown > button, button:not(.flat):not(.suggested-action):not(.destructive-action) {
                        background-color: #141419;
                        border: 1px solid rgba(255, 255, 255, 0.11);
                    }
                    entry:focus, dropdown > button:focus {
                        border-color: rgba(255, 255, 255, 0.28);
                    }
                    textview, textview text {
                        background-color: #0e0e12;
                    }
                    popover > contents {
                        background-color: #121217;
                        border: 1px solid rgba(255, 255, 255, 0.14);
                    }
                    separator {
                        background-color: rgba(255, 255, 255, 0.08);
                    }
                ");
            } else {
                op.load_from_data("");
            }
        }
    };
    apply_oled_css(style_mgr.is_dark());
    {
        let apply_fn = apply_oled_css.clone();
        style_mgr.connect_dark_notify(move |sm| {
            apply_fn(sm.is_dark());
        });
    }

    let about_btn = Button::from_icon_name("help-about-symbolic");
    about_btn.add_css_class("flat");
    about_btn.set_tooltip_text(Some(if is_ar { "عن البرنامج (FFmpeg Studio)" } else { "About FFmpeg Studio" }));
    header.pack_start(&about_btn);

    let settings_btn = Button::from_icon_name("preferences-system-symbolic");
    settings_btn.add_css_class("flat");
    settings_btn.set_tooltip_text(Some(if is_ar { "الإعدادات (المظهر واللغة)" } else { "Settings (Theme & Language)" }));
    header.pack_start(&settings_btn);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("FFmpeg Studio v0.6.1")
        .default_width(780)
        .default_height(600)
        .width_request(360)
        .height_request(420)
        .build();



    {
        let click_unfocus = gtk::GestureClick::new();
        click_unfocus.set_propagation_phase(gtk::PropagationPhase::Capture);
        let win_uf = window.clone();
        click_unfocus.connect_pressed(move |_, _, x, y| {
            if let Some(picked) = win_uf.pick(x, y, gtk::PickFlags::DEFAULT) {
                let mut cur = Some(picked);
                let mut is_editable = false;
                while let Some(w) = cur {
                    if w.downcast_ref::<Entry>().is_some() || w.downcast_ref::<TextView>().is_some() {
                        is_editable = true;
                        break;
                    }
                    cur = w.parent();
                }
                if !is_editable {
                    gtk::prelude::RootExt::set_focus(&win_uf, gtk::Widget::NONE);
                }
            }
        });
        window.add_controller(click_unfocus);
    }


    if let Some(display) = gdk::Display::default() {
        let apps_dir = glib::user_data_dir().join("icons/hicolor/scalable/apps");
        let _ = std::fs::create_dir_all(&apps_dir);
        let svg_bytes = include_bytes!("../assets/ffmpeg-studio.svg");
        let _ = std::fs::write(apps_dir.join("io.github.Alsawagh8.FfmpegStudio.svg"), svg_bytes);
    }

    {
        let win_about = window.clone();
        about_btn.connect_clicked(move |_| {
            let about = adw::AboutWindow::builder()
                .transient_for(&win_about)
                .modal(true)
                .application_name("FFmpeg Studio")
                .application_icon("io.github.Alsawagh8.FfmpegStudio")
                .version("0.6.1")
                .developer_name("Alsawagh8")
                .developers(vec!["Alsawagh8 https://github.com/Alsawagh8/ffmpeg-studio".to_string()])
                .website("https://github.com/Alsawagh8/ffmpeg-studio")
                .issue_url("https://github.com/Alsawagh8/ffmpeg-studio/issues")
                .license_type(gtk::License::Gpl30)
                .comments(&format!("{}\n\n🎬 {}", if is_ar {
                    "واجهة رسومية حديثة وسريعة تضع بين يديك كامل مزايا وترميزات وفلاتر FFmpeg بضغطة زر، مع دعم كامل لتسريع كروت الشاشة (VAAPI / NVENC / QSV / AMF / Vulkan) والمعالجات."
                } else {
                    "A modern, fast graphical interface putting the full power, encoders, and filters of FFmpeg at your fingertips, with full support for GPU hardware acceleration (VAAPI / NVENC / QSV / AMF / Vulkan) and multi-core CPUs."
                }, new_std_cmd("ffmpeg").arg("-version").output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|l| l.to_string())).unwrap_or_else(|| "FFmpeg not found".into())))
                .build();
            about.present();
        });
    }

    {
        let win_set = window.clone();
        let cur_th = Rc::new(RefCell::new(init_theme));
        let cur_lg = Rc::new(RefCell::new(init_lang));
        settings_btn.connect_clicked(move |_| {
            let dlg = adw::Window::builder()
                .transient_for(&win_set)
                .modal(true)
                .title(if is_ar { "⚙️ الإعدادات" } else { "⚙️ Settings" })
                .default_width(420)
                .default_height(260)
                .build();
            let root = Box::builder().orientation(Orientation::Vertical).spacing(12).build();
            let hb = adw::HeaderBar::new();
            root.append(&hb);

            let content = Box::builder().orientation(Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(16).margin_start(16).margin_end(16).build();

            let th_lbl = Label::builder().label(if is_ar { "🎨 مظهر الواجهة (Theme):" } else { "🎨 Appearance (Theme):" }).xalign(0.0).build();
            th_lbl.add_css_class("heading");
            let th_dd = DropDown::from_strings(if is_ar {
                &["حسب النظام (System Default)", "الوضع الليلي (Dark Mode)", "الوضع النهاري (Light Mode)"]
            } else {
                &["System Default", "Dark Mode", "Light Mode"]
            });
            th_dd.set_selected(match cur_th.borrow().as_str() { "dark" => 1, "light" => 2, _ => 0 });

            let lg_lbl = Label::builder().label(if is_ar { "🌐 لغة البرنامج (Interface Language):" } else { "🌐 Interface Language:" }).xalign(0.0).build();
            lg_lbl.add_css_class("heading");
            let lg_dd = DropDown::from_strings(if is_ar {
                &["تلقائي حسب النظام (System Auto)", "العربية (Arabic)", "English (الإنجليزية)"]
            } else {
                &["System Auto", "العربية (Arabic)", "English"]
            });
            lg_dd.set_selected(match cur_lg.borrow().as_str() { "ar" => 1, "en" => 2, _ => 0 });

            let note_lbl = Label::builder()
                .label(if is_ar { "ℹ️ ملاحظة: تغيير المظهر يُطبّق فوراً، وتغيير اللغة يُطبّق عند إعادة فتح البرنامج." } else { "ℹ️ Note: Theme applies immediately; language change takes effect after restarting the app." })
                .xalign(0.0).wrap(true).build();

            let (ct1, cl1) = (cur_th.clone(), cur_lg.clone());
            th_dd.connect_selected_notify(move |dd| {
                let val = match dd.selected() { 1 => "dark", 2 => "light", _ => "system" };
                *ct1.borrow_mut() = val.to_string();
                let sm = adw::StyleManager::default();
                match val {
                    "dark" => sm.set_color_scheme(adw::ColorScheme::ForceDark),
                    "light" => sm.set_color_scheme(adw::ColorScheme::ForceLight),
                    _ => sm.set_color_scheme(adw::ColorScheme::Default),
                }
                save_user_settings(val, &cl1.borrow());
            });

            let (ct2, cl2, nl2) = (cur_th.clone(), cur_lg.clone(), note_lbl.clone());
            lg_dd.connect_selected_notify(move |dd| {
                let val = match dd.selected() { 1 => "ar", 2 => "en", _ => "auto" };
                *cl2.borrow_mut() = val.to_string();
                save_user_settings(&ct2.borrow(), val);
                match val {
                    "ar" => nl2.set_text("ℹ️ يجب إعادة فتح البرنامج لتطبيق اللغة المختارة"),
                    "en" => nl2.set_text("ℹ️ Restart the app to apply the selected language"),
                    _ => nl2.set_text(if is_ar { "ℹ️ يجب إعادة فتح البرنامج لتطبيق اللغة المختارة" } else { "ℹ️ Restart the app to apply the selected language" }),
                }
            });

            content.append(&th_lbl);
            content.append(&th_dd);
            content.append(&lg_lbl);
            content.append(&lg_dd);
            content.append(&note_lbl);
            root.append(&content);
            dlg.set_content(Some(&root));
            dlg.present();
        });
    }

    // --- Tab 1: File & Format ---
    let general_box = make_tab_box();
    let select_btn = make_icon_btn("document-open-symbolic", if is_arabic_system() { "اختر ملف المصدر (أو اسحب الملف وأفلته هنا)" } else { "Select Source File (or Drag & Drop here)" });
    if let Some(hb) = select_btn.child().and_downcast::<Box>() {
        if let Some(lbl) = hb.last_child().and_downcast::<Label>() {
            lbl.set_wrap(true);
            lbl.set_justify(gtk::Justification::Center);
        }
    }
    let file_label = Label::new(Some((if is_arabic_system() { "لم يتم اختيار ملف" } else { "No file selected" })));
    file_label.set_wrap(true);

    let format_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).margin_start(2).margin_end(2).build();
    let format_dropdown = make_dropdown(&caps.formats, true);
    if caps.formats.first().map(|x| x.starts_with("__HDR__")).unwrap_or(false) && caps.formats.len() > 1 {
        format_dropdown.set_selected(1);
    }
    {
        let extra_fmts = caps.extra_formats.clone();
        let expanded_flag = Rc::new(std::cell::Cell::new(false));
        let last_valid_idx = Rc::new(std::cell::Cell::new(format_dropdown.selected()));
        format_dropdown.connect_selected_notify(move |dd| {
            let cur_txt = get_dropdown_text(dd, "");
            if cur_txt.starts_with("__HDR__") {
                let idx = dd.selected();
                if let Some(model) = dd.model() {
                    if idx + 1 < model.n_items() {
                        dd.set_selected(idx + 1);
                    }
                }
                return;
            }
            if !expanded_flag.get() && (cur_txt == "أخرى..." || cur_txt == "Other...") {
                expanded_flag.set(true);
                let restore_idx = last_valid_idx.get();
                if let Some(sl) = dd.model().and_downcast::<StringList>() {
                    let pos = dd.selected();
                    let hdr = if is_arabic_system() { "__HDR__4. أخرى" } else { "__HDR__4. Other" };
                    let mut add_items: Vec<&str> = Vec::with_capacity(extra_fmts.len() + 1);
                    add_items.push(hdr);
                    for x in &extra_fmts {
                        add_items.push(x.as_str());
                    }
                    sl.splice(pos, 1, &add_items);
                    dd.set_selected(restore_idx);
                    let dd_reopen = dd.clone();
                    glib::idle_add_local_once(move || {
                        dd_reopen.activate();
                    });
                }
                return;
            }
            last_valid_idx.set(dd.selected());
        });
    }
    format_dropdown.set_hexpand(true);
    format_dropdown.set_size_request(110, -1);
    let format_help_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("dialog-information-symbolic").label(if is_arabic_system() { "خيارات الصيغة" } else { "Format Options" }).build()).build();
    format_row.append(&format_dropdown);
    format_row.append(&format_help_btn);

    let output_name_entry = Entry::builder()
        .placeholder_text((if is_arabic_system() { "اختر مجلد الحفظ أو اتركه فارغاً للحفظ بجانب المصدر" } else { "Choose output folder or leave empty for auto Name(1).ext" }))
        .hexpand(true)
        .width_chars(12)
        .build();
    let out_pick_dir_btn = make_icon_btn("folder-open-symbolic", if is_arabic_system() { "اختر مجلد" } else { "Choose Folder" });
    let out_clear_btn = Button::from_icon_name("edit-clear-symbolic");
    out_clear_btn.set_tooltip_text(Some(if is_arabic_system() { "مسح المسار المخصص" } else { "Clear custom output path" }));
    let out_row = Box::builder().orientation(Orientation::Horizontal).spacing(6).build();
    out_row.append(&output_name_entry);
    out_row.append(&out_pick_dir_btn);
    out_row.append(&out_clear_btn);

    let dir_rt = if is_arabic_system() { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr };
    let media_info_label = Label::new(Some((if is_arabic_system() { "معلومات الملف ستظهر هنا..." } else { "Media information will appear here..." })));
    media_info_label.set_direction(dir_rt);
    media_info_label.set_wrap(false);
    media_info_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    media_info_label.set_hexpand(true);
    media_info_label.set_halign(gtk::Align::Fill);
    media_info_label.set_xalign(0.0);
    media_info_label.set_justify(gtk::Justification::Left);
    media_info_label.set_yalign(0.0);
    media_info_label.set_selectable(true);
    media_info_label.set_margin_top(12);
    media_info_label.set_margin_bottom(12);
    media_info_label.set_margin_start(12);
    media_info_label.set_margin_end(12);

    let info_scroll = ScrolledWindow::builder()
        .min_content_height(240)
        .max_content_height(240)
        .propagate_natural_height(false)
        .vexpand(false)
        .hexpand(true)
        .css_classes(["card"])
        .child(&media_info_label)
        .build();
    info_scroll.set_direction(gtk::TextDirection::Ltr);
    info_scroll.set_size_request(-1, 240);

    general_box.append(&select_btn);
    general_box.append(&file_label);
    general_box.append(&Label::new(Some((if is_arabic_system() { "صيغة الإخراج (Format):" } else { "Output Format:" }))));
    general_box.append(&format_row);
    let rgb264_fmt_warn = Box::builder().orientation(Orientation::Horizontal).spacing(6).build();
    let rgb264_fmt_ico = gtk::Image::from_icon_name("dialog-warning-symbolic");
    let rgb264_fmt_lbl = Label::new(None);
    rgb264_fmt_lbl.set_wrap(true);
    rgb264_fmt_lbl.set_hexpand(true);
    rgb264_fmt_lbl.set_xalign(0.0);
    rgb264_fmt_warn.append(&rgb264_fmt_ico);
    rgb264_fmt_warn.append(&rgb264_fmt_lbl);
    rgb264_fmt_warn.add_css_class("warning");
    rgb264_fmt_warn.set_visible(false);
    general_box.append(&rgb264_fmt_warn);
    general_box.append(&Label::new(Some((if is_arabic_system() { "مسار الحفظ المخصص:" } else { "Custom Output Path:" }))));
    general_box.append(&out_row);
    general_box.append(&Label::new(Some((if is_arabic_system() { "تفاصيل الملف (ffprobe):" } else { "Media Details (ffprobe):" }))));
    let split_area = Box::builder()
        .orientation(Orientation::Horizontal)
        .spacing(12)
        .vexpand(true)
        .hexpand(true)
        .homogeneous(false)
        .build();
    info_scroll.set_size_request(310, -1);
    media_info_label.set_wrap(true);
    media_info_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);

    let preview_slot = Box::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .vexpand(false)
        .hexpand(true)
        .css_classes(["card"])
        .build();
    preview_slot.set_size_request(-1, 240);
    let prev_hint = Label::new(Some(if is_ar { "🖼️ منطقة معاينة لقطات الفيديو" } else { "🖼️ Video Preview Frames Area" }));
    prev_hint.set_vexpand(true);
    prev_hint.set_opacity(0.45);
    preview_slot.append(&prev_hint);

        split_area.append(&info_scroll);
    split_area.append(&preview_slot);
    general_box.append(&split_area);
    split_area.append(&info_scroll);
    split_area.append(&preview_slot);
    general_box.append(&split_area);
    view_stack.add_titled_with_icon(&wrap_in_scroll(&general_box), Some("general"), if is_ar { "الملف والصيغة" } else { "File & Format" }, "folder-open-symbolic");

    // --- Tab 2: Video ---
    let video_box = make_tab_box();
    let video_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let video_dropdown = make_dropdown(&caps.video_encoders, true);
    let vd_fac = gtk::SignalListItemFactory::new();
    vd_fac.connect_setup(|_, obj| {
        if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
            let lbl = Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(26).build();
            item.set_child(Some(&lbl));
        }
    });
    vd_fac.connect_bind(|_, obj| {
        if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
            if let (Some(lbl), Some(so)) = (item.child().and_downcast::<Label>(), item.item().and_downcast::<gtk::StringObject>()) {
                lbl.set_text(&so.string());
            }
        }
    });
    video_dropdown.set_factory(Some(&vd_fac));
    video_dropdown.set_hexpand(true);
    let video_help_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("dialog-information-symbolic").label(if is_arabic_system() { "خيارات الترميز" } else { "Codec Options" }).build()).build();
    let trim_btn = make_scissors_btn(if is_ar { "قص الفيديو" } else { "Trim Video" });
    trim_btn.set_tooltip_text(Some(if is_ar { "فتح استوديو قص الفيديو بالثواني وأجزاء الثانية" } else { "Open precision Video Trim Studio" }));
    video_row.append(&video_dropdown);
    video_row.append(&trim_btn);
    video_row.append(&video_help_btn);

    let crf_entry = Entry::builder().placeholder_text((if is_arabic_system() { "مثال: 23 (أو 30 لـ svtav1)" } else { "e.g. 23 (or 30 for svtav1)" })).build();
    let v_bitrate_entry = Entry::builder().placeholder_text((if is_arabic_system() { "مثال: 5000k" } else { "e.g. 5000k" })).build();
    let fps_entry = Entry::builder().placeholder_text((if is_arabic_system() { "مثال: 30 أو 60" } else { "e.g. 30 or 60" })).build();

    let preset_label = Label::new(Some((if is_arabic_system() { "سرعة الضغط (-preset):" } else { "Encoding Speed (-preset):" })));
    let preset_dropdown = DropDown::new(
        Some(StringList::new(&[(if is_arabic_system() { "غير متاح لهذا الترميز" } else { "Not available for this codec" })])),
        gtk::Expression::NONE,
    );
    preset_dropdown.set_sensitive(false);

    let extra_v_args = Entry::builder()
        .placeholder_text((if is_arabic_system() { "وسائط فيديو إضافية (مثال: -pix_fmt yuv420p)" } else { "Extra video flags (e.g. -pix_fmt yuv420p)" }))
        .build();

    video_box.append(&Label::new(Some((if is_arabic_system() { "ترميز الفيديو (-c:v):" } else { "Video Codec (-c:v):" }))));
    video_box.append(&video_row);
    let trim_start_entry = Entry::new();
    let trim_end_entry = Entry::new();
    video_box.append(&Label::new(Some((if is_arabic_system() { "معامل الجودة (-crf / CQ / QP):" } else { "Quality Factor (-crf / CQ / QP):" }))));
    let crf_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let crf_items: Vec<&str> = if is_ar {
        vec![
            "افتراضي (Default)",
            "14 - جودة شبه أصلية (Near Lossless)",
            "18 - جودة سينمائية فائقة (Visually Lossless)",
            "20 - جودة عالية جداً (High Quality)",
            "22 - موصى به / متوازن ممتاز (Recommended)",
            "24 - جودة جيدة وحجم أصغر (Balanced)",
            "28 - ضغط عالٍ للويب (Compact / Web)",
            "32 - حجم صغير جداً (Small Size)",
            "✏️ مخصص (Custom)...",
        ]
    } else {
        vec![
            "Default",
            "14 - Near Lossless",
            "18 - Visually Lossless (Cinema)",
            "20 - High Quality",
            "22 - Recommended (Sweet Spot)",
            "24 - Balanced (Smaller Size)",
            "28 - Compact / Web",
            "32 - Very Small Size",
            "✏️ Custom...",
        ]
    };
    let crf_dd = DropDown::new(Some(StringList::new(&crf_items)), gtk::Expression::NONE);
    crf_dd.set_hexpand(true);
    crf_entry.set_placeholder_text(Some(if is_ar { "اكتب الرقم (مثال: 19)" } else { "Value (e.g. 19)" }));
    crf_entry.set_width_chars(10);
    crf_entry.set_visible(false);
    {
        let ce = crf_entry.clone();
        crf_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected();
            if idx == 0 {
                ce.set_visible(false);
                ce.set_text("");
            } else if idx == 8 {
                ce.set_visible(true);
                ce.grab_focus();
            } else {
                ce.set_visible(false);
                let val = match idx {
                    1 => "14", 2 => "18", 3 => "20", 4 => "22", 5 => "24", 6 => "28", 7 => "32", _ => ""
                };
                ce.set_text(val);
            }
        });
    }
    crf_row.append(&crf_dd);
    crf_row.append(&crf_entry);
    video_box.append(&crf_row);
    video_box.append(&Label::new(Some((if is_arabic_system() { "معدل البت (-b:v):" } else { "Video Bitrate (-b:v):" }))));
    video_box.append(&v_bitrate_entry);
    video_box.append(&Label::new(Some((if is_arabic_system() { "معدل الإطارات (-r):" } else { "Frame Rate (-r):" }))));
    video_box.append(&fps_entry);
    video_box.append(&preset_label);
    video_box.append(&preset_dropdown);
    let pix_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let pix_dd = DropDown::new(Some(StringList::new(&if is_ar { vec!["عمق الألوان: 8-bit (افتراضي)","10-bit","12-bit","تلقائي حسب المصدر"] } else { vec!["Color Depth: 8-bit (Default)","10-bit","12-bit","Auto (Source)"] })), gtk::Expression::NONE);
    pix_dd.set_hexpand(true);
    let chroma_dd = DropDown::new(Some(StringList::new(&if is_ar { vec!["تنسيق البكسل: 4:2:0 (قياسي)","4:2:2 (احترافي)","4:4:4 (كامل)"] } else { vec!["Chroma: 4:2:0 (Standard)","Chroma: 4:2:2 (Pro)","Chroma: 4:4:4 (Full)"] })), gtk::Expression::NONE);
    chroma_dd.set_hexpand(true);
    pix_row.append(&pix_dd);
    pix_row.append(&chroma_dd);
    video_box.append(&pix_row);
    let chroma_warn = Box::builder().orientation(Orientation::Horizontal).spacing(6).build();
    let warn_ico = gtk::Image::from_icon_name("dialog-warning-symbolic");
    let warn_lbl = Label::new(Some(if is_ar {
        "الترميز المختار لا يدعم 4:2:2 أو 4:4:4 على هذا العتاد؛ اختر (libx265 / libx264 / libaom-av1) أو Intel QSV للحصول على 4:2:2 أو 4:4:4."
    } else {
        "The selected encoder does not support 4:2:2 or 4:4:4 here; choose (libx265 / libx264 / libaom-av1) or Intel QSV for 4:2:2 or 4:4:4."
    }));
    warn_lbl.set_wrap(true);
    warn_lbl.set_hexpand(true);
    let chroma_close = Button::from_icon_name("window-close-symbolic");
    chroma_close.add_css_class("flat");
    chroma_close.set_valign(gtk::Align::Center);
    chroma_close.set_tooltip_text(Some(if is_ar { "إغلاق التحذير" } else { "Dismiss warning" }));
    {
        let cw_c = chroma_warn.clone();
        chroma_close.connect_clicked(move |_| cw_c.set_visible(false));
    }
    chroma_warn.append(&warn_ico);
    chroma_warn.append(&warn_lbl);
    chroma_warn.append(&chroma_close);
    chroma_warn.add_css_class("warning");
    chroma_warn.set_visible(false);
    video_box.append(&chroma_warn);
    let rgb264_warn = Box::builder().orientation(Orientation::Horizontal).spacing(6).build();
    let rgb264_ico = gtk::Image::from_icon_name("dialog-warning-symbolic");
    let rgb264_lbl = Label::new(None);
    rgb264_lbl.set_wrap(true);
    rgb264_lbl.set_hexpand(true);
    rgb264_lbl.set_xalign(0.0);
    let rgb264_close = Button::from_icon_name("window-close-symbolic");
    rgb264_close.add_css_class("flat");
    rgb264_close.set_valign(gtk::Align::Center);
    rgb264_close.set_tooltip_text(Some(if is_ar { "إغلاق التحذير" } else { "Dismiss warning" }));
    {
        let w_c = rgb264_warn.clone();
        rgb264_close.connect_clicked(move |_| w_c.set_visible(false));
    }
    rgb264_warn.append(&rgb264_ico);
    rgb264_warn.append(&rgb264_lbl);
    rgb264_warn.append(&rgb264_close);
    rgb264_warn.add_css_class("warning");
    rgb264_warn.set_visible(false);
    video_box.append(&rgb264_warn);
    {
        let v_u = video_dropdown.clone();
        let p_u = pix_dd.clone();
        let c_u = chroma_dd.clone();
        let fmt_u = format_dropdown.clone();
        let w_u = rgb264_warn.clone();
        let l_u = rgb264_lbl.clone();
        let cbtn_u = rgb264_close.clone();
        let wf_u = rgb264_fmt_warn.clone();
        let lf_u = rgb264_fmt_lbl.clone();
        let update_rgb264_warn = move || {
            let vc_sel = get_dropdown_text(&v_u, "").split_whitespace().next().unwrap_or("").to_lowercase();
            let fmt_check = get_dropdown_text(&fmt_u, "mkv").to_lowercase();
            if vc_sel != "libx264rgb" {
                if let Some(vmsg) = check_video_compat_msg(&fmt_check, &vc_sel, is_ar) {
                    l_u.set_text(&vmsg);
                    cbtn_u.set_visible(false);
                    w_u.set_visible(true);
                } else {
                    w_u.set_visible(false);

                }
                return;
            }
            let bad_pix = p_u.selected() != 0 || c_u.selected() != 2;
            let fmt_raw = get_dropdown_text(&fmt_u, "mkv").to_lowercase();
            let fmt_tok = fmt_raw.split(|c: char| !c.is_alphanumeric()).find(|t| !t.is_empty()).unwrap_or("mkv").to_string();
            let supported_fmts = ["mkv", "matroska", "mp4", "mov", "avi", "ts", "mpegts", "m2ts", "flv", "nut", "ismv"];
            let bad_fmt = !fmt_tok.is_empty() && !supported_fmts.contains(&fmt_tok.as_str());
            if bad_fmt {
                let fmsg = if is_ar {
                    format!("تحذير: ترميز libx264rgb لا يدعم صيغة ({})؛ يُنصح باستخدام حاوية mkv أو mp4 أو mov أو avi.", fmt_tok)
                } else {
                    format!("Warning: libx264rgb does not support container ({}); use mkv, mp4, mov, or avi instead.", fmt_tok)
                };
                lf_u.set_text(&fmsg);
                wf_u.set_visible(true);
            } else {
                wf_u.set_visible(false);
            }
            if !bad_pix && !bad_fmt {
                w_u.set_visible(false);
                return;
            }
            let msg = match (bad_pix, bad_fmt) {
                (true, true) => if is_ar {
                    format!("تحذير: ترميز libx264rgb يدعم عمق 8-bit وتنسيق 4:4:4 فقط، كما أن صيغة ({}) غير مدعومة (استخدم mkv أو mp4 أو mov أو avi).", fmt_tok)
                } else {
                    format!("Warning: libx264rgb only supports 8-bit 4:4:4, and container ({}) is unsupported (use mkv, mp4, mov, or avi).", fmt_tok)
                },
                (true, false) => if is_ar {
                    "تحذير: ترميز libx264rgb يدعم عمق 8-bit وتنسيق 4:4:4 (RGB) فقط؛ أي إعداد آخر غير مدعوم رسمياً.".to_string()
                } else {
                    "Warning: libx264rgb only supports 8-bit 4:4:4 (RGB); other bit depths or chroma settings are not natively supported.".to_string()
                },
                (false, true) => if is_ar {
                    format!("تحذير: ترميز libx264rgb لا يدعم صيغة ({})؛ يُنصح باستخدام حاوية mkv أو mp4 أو mov أو avi.", fmt_tok)
                } else {
                    format!("Warning: libx264rgb does not support container ({}); use mkv, mp4, mov, or avi instead.", fmt_tok)
                },
                (false, false) => String::new(),
            };
            l_u.set_text(&msg);
            cbtn_u.set_visible(!bad_fmt);
            w_u.set_visible(true);
        };
        let f1 = update_rgb264_warn.clone();
        video_dropdown.connect_selected_notify(move |_| f1());
        let f2 = update_rgb264_warn.clone();
        pix_dd.connect_selected_notify(move |_| f2());
        let f3 = update_rgb264_warn.clone();
        chroma_dd.connect_selected_notify(move |_| f3());
        let f4 = update_rgb264_warn.clone();
        format_dropdown.connect_selected_notify(move |_| f4());
        update_rgb264_warn();
    }

    video_box.append(&Label::new(Some((if is_arabic_system() { "خيارات فيديو مخصصة:" } else { "Custom Video Flags:" }))));
    video_box.append(&extra_v_args);

    let decomp_sep = gtk::Separator::new(Orientation::Horizontal);
    decomp_sep.set_margin_top(8);
    video_box.append(&decomp_sep);
    let decomp_lbl = make_section_heading("emblem-synchronizing-symbolic", if is_ar { "فك الضغط وإعادة ضغط الفيديو (Decompress & Smart Re-Compress)" } else { "Video Decompress & Smart Re-Compress" });
    video_box.append(&decomp_lbl);

    let decomp_dd = DropDown::from_strings(if is_ar {
        &[
            "اختر قالب فك ضغط وسيط أو إعادة ضغط...",
            "🗜️ فك ضغط بدون فقدان جودة — Lossless FFV1 (للأرشفة والمونتاج - MKV)",
            "[GPU] فك ضغط فائق السرعة — Lossless UTVideo (MKV)",
            "🎬 فك ضغط مونتاج احترافي — Apple ProRes 422 HQ (MOV)",
            "🎬 فك ضغط مونتاج سريع — Avid DNxHR HQ (MOV)",
            "📦 إعادة ضغط متوازن عالي الجودة (HEVC / CRF 22)",
            "📦 إعادة ضغط حديث أصغر حجماً (AV1 / CRF 26)",
            "📉 تقليص قوي للحجم مع جودة ممتازة (HEVC / CRF 28)",
            "🌐 أقصى ضغط للمشاركة والويب (H.264 / CRF 30 + 1080p)",
        ]
    } else {
        &[
            "Select Decompress or Re-Compress preset...",
            "🗜️ Lossless Decompress — FFV1 Archival / Editing (MKV)",
            "[GPU] Ultra-Fast Lossless Decompress — UTVideo (MKV)",
            "🎬 Editing Intermediate — Apple ProRes 422 HQ (MOV)",
            "🎬 Fast Editing Intermediate — Avid DNxHR HQ (MOV)",
            "📦 Balanced High-Quality Re-Compress (HEVC / CRF 22)",
            "📦 Compact Modern Re-Compress (AV1 / CRF 26)",
            "📉 Strong Size Reduction (HEVC / CRF 28)",
            "🌐 Max Web & Sharing Compression (H.264 / CRF 30 + 1080p)",
        ]
    });
    decomp_dd.set_hexpand(true);
    video_box.append(&decomp_dd);



    let vframes_sep = gtk::Separator::new(Orientation::Horizontal);
    vframes_sep.set_margin_top(8);
    video_box.append(&vframes_sep);
    let vframes_lbl = make_section_heading("camera-photo-symbolic", if is_ar { "استخراج صور من الفيديو (Extract Video Frames)" } else { "Extract Video Frames" });
    video_box.append(&vframes_lbl);

    let vf_mode_dd = DropDown::from_strings(if is_ar {
        &["لقطة واحدة عند وقت محدد", "لقطة كل X ثانية", "لقطات تغيّر المشهد تلقائياً", "استخراج جميع فريمات الفيديو بالكامل (كل فريم)"]
    } else {
        &["Single Frame at Timestamp", "1 Frame Every N Seconds", "Scene Change Keyframes", "Extract All Video Frames (Every Frame)"]
    });
    vf_mode_dd.set_hexpand(true);
    let vf_val_en = Entry::builder().text("00:00:05").placeholder_text(if is_ar { "الوقت (00:01:30) أو الثواني (5)" } else { "Timestamp (00:01:30) or Seconds (5)" }).width_chars(14).build();
    let vf_fmt_dd = DropDown::from_strings(&["JPEG", "PNG", "WebP", "AVIF"]);
    let vf_res_dd = DropDown::from_strings(if is_ar {
        &["الأبعاد: 1080p (سريع)", "الأبعاد: 720p (خفيف جداً)", "الأبعاد: أصلية (Original)"]
    } else {
        &["Size: 1080p (Fast)", "Size: 720p (Ultra-Light)", "Size: Original"]
    });
    let vf_extract_btn = Button::builder().label(if is_ar { "استخراج الصور الآن" } else { "Extract Frames Now" }).build();
    vf_extract_btn.add_css_class("suggested-action");

    {
        let ve_m = vf_val_en.clone();
        vf_mode_dd.connect_selected_notify(move |dd| {
            ve_m.set_visible(dd.selected() != 3);
            match dd.selected() {
                0 => ve_m.set_text("00:00:05"),
                1 => ve_m.set_text("5"),
                2 => ve_m.set_text("0.35"),
                _ => {}
            }
        });
    }
    for w in [&decomp_dd, &vf_mode_dd, &vf_res_dd] { w.set_size_request(110, -1); }
    vf_res_dd.set_hexpand(true);
    let vf_row1 = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    vf_row1.append(&vf_mode_dd);
    vf_row1.append(&vf_val_en);
    let vf_row2 = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    vf_row2.append(&vf_fmt_dd);
    vf_row2.append(&vf_res_dd);
    vf_row2.append(&vf_extract_btn);
    video_box.append(&vf_row1);
    video_box.append(&vf_row2);



    view_stack.add_titled_with_icon(&wrap_in_scroll(&video_box), Some("video"), (if is_arabic_system() { "الفيديو" } else { "Video" }), "video-x-generic-symbolic");

    // --- Tab 3: Audio ---
    let audio_box = make_tab_box();
    let audio_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let audio_dropdown = make_dropdown(&caps.audio_encoders, true);
    audio_dropdown.set_hexpand(true);
    let audio_help_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("dialog-information-symbolic").label(if is_arabic_system() { "خيارات الترميز" } else { "Codec Options" }).build()).build();
    let audio_extract_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("audio-x-generic-symbolic").label(if is_arabic_system() { "استخراج الصوت" } else { "Extract Audio" }).build()).build();
    audio_extract_btn.set_tooltip_text(Some(if is_arabic_system() { "استخراج الصوت من الفيديو بسرعة (بدون فقدان جودة أو MP3 / AAC / FLAC / WAV)" } else { "Extract audio from video quickly (Lossless Copy or MP3 / AAC / FLAC / WAV)" }));
    audio_row.append(&audio_dropdown);
    audio_row.append(&audio_extract_btn);
    audio_row.append(&audio_help_btn);

    let a_bitrate_opts: Vec<String> = vec![
        (if is_arabic_system() { "Auto (تلقائي)" } else { "Auto" }).to_string(),
        "96k".to_string(),
        "128k".to_string(),
        "160k".to_string(),
        "192k".to_string(),
        "256k".to_string(),
        "320k".to_string(),
        "512k".to_string(),
        "640k".to_string(),
        "648k".to_string(),
        "768k".to_string(),
        (if is_arabic_system() { "Custom (مخصص)" } else { "Custom" }).to_string(),
    ];
    let a_bitrate_dd = make_dropdown(&a_bitrate_opts, false);
    let a_bitrate_entry = Entry::builder()
        .placeholder_text(if is_arabic_system() { "أدخل معدل البت المخصص (مثال: 448k أو 448)" } else { "Enter custom bitrate (e.g. 448k or 448)" })
        .build();
    a_bitrate_entry.set_visible(false);
    {
        let abe = a_bitrate_entry.clone();
        a_bitrate_dd.connect_selected_notify(move |dd| {
            abe.set_visible(dd.selected() == 11);
        });
    }

    let channels_opts: Vec<String> = vec![
        (if is_arabic_system() { "Original (الأصلية)" } else { "Original" }).to_string(),
        "Mono (1.0)".to_string(),
        "Stereo (2.0)".to_string(),
        "2.1 Surround (3)".to_string(),
        "5.1 Surround (6)".to_string(),
        "7.1 Surround (8)".to_string(),
        (if is_arabic_system() { "Custom (مخصص)" } else { "Custom" }).to_string(),
    ];
    let channels_dd = make_dropdown(&channels_opts, false);
    let channels_entry = Entry::builder()
        .placeholder_text(if is_arabic_system() { "أدخل عدد القنوات المخصص (مثال: 4 أو 10)" } else { "Enter custom channels (e.g. 4 or 10)" })
        .build();
    channels_entry.set_visible(false);
    {
        let ace = channels_entry.clone();
        channels_dd.connect_selected_notify(move |dd| {
            ace.set_visible(dd.selected() == 6);
        });
    }

    let sample_rate_opts: Vec<String> = vec![
        (if is_arabic_system() { "Original (الأصلي)" } else { "Original" }).to_string(),
        "32000 Hz".to_string(),
        "44100 Hz".to_string(),
        "48000 Hz".to_string(),
        "96000 Hz".to_string(),
        "192000 Hz".to_string(),
        (if is_arabic_system() { "Custom (مخصص)" } else { "Custom" }).to_string(),
    ];
    let sample_rate_dd = make_dropdown(&sample_rate_opts, false);
    let sample_rate_entry = Entry::builder()
        .placeholder_text(if is_arabic_system() { "أدخل تردد العينات بالهرتز (مثال: 88200 أو 22050)" } else { "Enter custom sample rate in Hz (e.g. 88200)" })
        .build();
    sample_rate_entry.set_visible(false);
    {
        let are = sample_rate_entry.clone();
        sample_rate_dd.connect_selected_notify(move |dd| {
            are.set_visible(dd.selected() == 6);
        });
    }

    let volume_opts: Vec<String> = vec![
        (if is_arabic_system() { "Original (0 dB)" } else { "Original (0 dB)" }).to_string(),
        "-6 dB".to_string(),
        "-3 dB".to_string(),
        "+3 dB".to_string(),
        "+6 dB".to_string(),
        "+10 dB".to_string(),
        "+12 dB".to_string(),
        (if is_arabic_system() { "Custom (مخصص)" } else { "Custom" }).to_string(),
    ];
    let volume_dd = make_dropdown(&volume_opts, false);
    let volume_custom_entry = Entry::builder()
        .placeholder_text(if is_arabic_system() { "أدخل قيمة الصوت بالديسيبل (مثال: 4.5 أو -8)" } else { "Enter volume in dB (e.g. 4.5 or -8)" })
        .build();
    volume_custom_entry.set_visible(false);
    {
        let vce = volume_custom_entry.clone();
        volume_dd.connect_selected_notify(move |dd| {
            vce.set_visible(dd.selected() == 7);
        });
    }

    let loudnorm_chk = gtk::CheckButton::with_label(if is_arabic_system() {
        "تطبيع مستوى الصوت الذكي (Loudness Normalization - EBU R128)"
    } else {
        "Smart Loudness Normalization (EBU R128 - loudnorm)"
    });

    {
        let (bd, be, cd, ce, sd, se, vd, ve, lc) = (
            a_bitrate_dd.clone(), a_bitrate_entry.clone(),
            channels_dd.clone(), channels_entry.clone(),
            sample_rate_dd.clone(), sample_rate_entry.clone(),
            volume_dd.clone(), volume_custom_entry.clone(),
            loudnorm_chk.clone(),
        );
        audio_dropdown.connect_selected_notify(move |dd| {
            let txt = get_dropdown_text(dd, "copy");
            let active = txt != "copy" && !txt.starts_with("none");
            for w in [
                bd.upcast_ref::<gtk::Widget>(), be.upcast_ref::<gtk::Widget>(),
                cd.upcast_ref::<gtk::Widget>(), ce.upcast_ref::<gtk::Widget>(),
                sd.upcast_ref::<gtk::Widget>(), se.upcast_ref::<gtk::Widget>(),
                vd.upcast_ref::<gtk::Widget>(), ve.upcast_ref::<gtk::Widget>(),
                lc.upcast_ref::<gtk::Widget>(),
            ] {
                w.set_sensitive(active);
            }
        });
    }

    let audio_warn_lbl = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .visible(false)
        .build();
    audio_warn_lbl.add_css_class("warning");

    audio_box.append(&Label::new(Some(if is_arabic_system() { "ترميز الصوت (-c:a):" } else { "Audio Codec (-c:a):" })));
    audio_box.append(&audio_row);
    let audio_warn_row = Box::builder().orientation(Orientation::Horizontal).spacing(6).visible(false).build();
    audio_warn_lbl.set_hexpand(true);
    let audio_warn_close = Button::from_icon_name("window-close-symbolic");
    audio_warn_close.add_css_class("flat");
    audio_warn_close.set_valign(gtk::Align::Center);
    audio_warn_close.set_tooltip_text(Some(if is_arabic_system() { "إغلاق التحذير" } else { "Dismiss warning" }));
    {
        let aw_l = audio_warn_lbl.clone();
        audio_warn_close.connect_clicked(move |_| aw_l.set_visible(false));
    }
    {
        let aw_r = audio_warn_row.clone();
        audio_warn_lbl.connect_visible_notify(move |lbl| aw_r.set_visible(lbl.is_visible()));
    }
    audio_warn_row.append(&audio_warn_lbl);
    audio_warn_row.append(&audio_warn_close);
    audio_box.append(&audio_warn_row);
    audio_box.append(&Label::new(Some(if is_arabic_system() { "معدل البت (-b:a):" } else { "Audio Bitrate (-b:a):" })));
    audio_box.append(&a_bitrate_dd);
    audio_box.append(&a_bitrate_entry);
    audio_box.append(&Label::new(Some(if is_arabic_system() { "قنوات الصوت (-ac):" } else { "Audio Channels (-ac):" })));
    audio_box.append(&channels_dd);
    audio_box.append(&channels_entry);
    audio_box.append(&Label::new(Some(if is_arabic_system() { "تردد العينات (-ar):" } else { "Sample Rate (-ar):" })));
    audio_box.append(&sample_rate_dd);
    audio_box.append(&sample_rate_entry);
    audio_box.append(&Label::new(Some(if is_arabic_system() { "مستوى الصوت (Volume dB):" } else { "Audio Volume (dB):" })));
    audio_box.append(&volume_dd);
    audio_box.append(&volume_custom_entry);
    let audio_select_chk = gtk::CheckButton::with_label(if is_arabic_system() { "تحديد مسارات الصوت يدوياً (عند تعدد الأصوات / Dolby Atmos)" } else { "Select Audio Tracks Manually (Multi-Audio / Dolby Atmos)" });
    audio_select_chk.set_active(false);
    audio_select_chk.set_sensitive(false);
    let audio_tracks_box = Box::builder().orientation(Orientation::Vertical).spacing(4).margin_start(12).visible(false).build();
    let audio_track_checks: Rc<RefCell<Vec<gtk::CheckButton>>> = Rc::new(RefCell::new(Vec::new()));
    let suppress_track_refresh = Rc::new(std::cell::Cell::new(false));
    let late_refresh: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    {
        let (atb, atcs, sel_f, lr, sup) = (audio_tracks_box.clone(), audio_track_checks.clone(), selected_file.clone(), late_refresh.clone(), suppress_track_refresh.clone());
        audio_select_chk.connect_toggled(move |c| {
            let show = c.is_active();
            if show {
                while let Some(ch) = atb.first_child() { atb.remove(&ch); }
                atcs.borrow_mut().clear();
                if let Some(ref path) = *sel_f.borrow() {
                    let list = probe_audio_tracks(path, is_arabic_system());
                    for (i, atr) in list.iter().enumerate() {
                        let cb = gtk::CheckButton::with_label(atr);
                        cb.set_active(i == 0);
                        let (lr2, s2) = (lr.clone(), sup.clone());
                        cb.connect_toggled(move |_| { if !s2.get() { if let Some(ref f) = *lr2.borrow() { f(); } } });
                        atb.append(&cb);
                        atcs.borrow_mut().push(cb);
                    }
                }
            }
            atb.set_visible(show);
            if let Some(ref f) = *lr.borrow() { f(); }
        });
    }
    audio_box.append(&loudnorm_chk);
    audio_box.append(&audio_select_chk);
    audio_box.append(&audio_tracks_box);
    view_stack.add_titled_with_icon(&wrap_in_scroll(&audio_box), Some("audio"), (if is_arabic_system() { "الصوت" } else { "Audio" }), "audio-x-generic-symbolic");

    let sub_box = make_tab_box();
    let hb_bar = Box::builder().orientation(Orientation::Horizontal).spacing(6).build();
    let hb_all_btn = Button::with_label(if is_ar { "✅ كل التراكات" } else { "✅ All Tracks" });
    let hb_none_btn = Button::with_label(if is_ar { "🚫 إلغاء الكل" } else { "🚫 None" });
    let hb_scan_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("view-refresh-symbolic").label(if is_ar { "فحص التراكات" } else { "Scan Tracks" }).build()).build();
    hb_bar.append(&hb_all_btn);
    hb_bar.append(&hb_none_btn);
    hb_bar.append(&hb_scan_btn);

    let tracks_list_box = Box::builder().orientation(Orientation::Vertical).spacing(4).build();
    let empty_trk_lbl = Label::new(Some(if is_ar { "اختر ملف فيديو أو اضغط 'فحص التراكات' لعرض الترجمات الداخلية" } else { "Select a video or click 'Scan Tracks' to list internal subtitles" }));
    empty_trk_lbl.set_xalign(0.0);
    tracks_list_box.append(&empty_trk_lbl);
    let track_checks: Rc<RefCell<Vec<gtk::CheckButton>>> = Rc::new(RefCell::new(Vec::new()));

    let sub_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let sub_sel_btn = make_icon_btn("document-open-symbolic", if is_ar { "اختر ملف ترجمة (.ass/.srt)" } else { "Select Subtitle (.ass/.srt)" }); sub_sel_btn.set_hexpand(true);
    let sub_clr_btn = make_icon_btn("user-trash-symbolic", if is_ar { "مسح" } else { "Clear" });
    sub_row.append(&sub_sel_btn); sub_row.append(&sub_clr_btn);
    let sub_en = Entry::builder().placeholder_text(if is_ar { "مسار الترجمة الخارجية..." } else { "External subtitle path..." }).build();
    let sub_mode = DropDown::new(Some(StringList::new(&if is_ar { vec!["بدون ترجمة خارجية","حرق الترجمة (Hardsub)","مسار منفصل (Softsub)"] } else { vec!["No external subtitle","Burn-in (Hardsub)","Soft Subtitle (Softsub)"] })), gtk::Expression::NONE);
    let sub_size = DropDown::new(Some(StringList::new(&if is_ar { vec!["حجم الخط: افتراضي (تنسيق الملف)","16","20","24","28","34"] } else { vec!["Size: Default (File Style)","16","20","24","28","34"] })), gtk::Expression::NONE);
    let sub_col = DropDown::new(Some(StringList::new(&if is_ar { vec!["لون الخط: افتراضي (تنسيق الملف)","أبيض","أصفر","سماوي","أخضر"] } else { vec!["Color: Default (File Style)","White","Yellow","Cyan","Lime"] })), gtk::Expression::NONE);
    let mut font_names: Vec<String> = sub_box
        .pango_context()
        .font_map()
        .map(|fm| fm.list_families().into_iter().map(|f| f.name().to_string()).collect())
        .unwrap_or_default();
    font_names.sort_by_key(|a| a.to_lowercase());
    font_names.dedup();
    let mut font_items = vec![if is_ar { "خط الترجمة: افتراضي (تنسيق الملف)".to_string() } else { "Subtitle Font: Default (File Style)".to_string() }];
    font_items.extend(font_names);
    let font_refs: Vec<&str> = font_items.iter().map(|x| x.as_str()).collect();
    let sub_font_dd = DropDown::new(Some(StringList::new(&font_refs)), Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    sub_font_dd.set_enable_search(true);
    sub_font_dd.set_hexpand(true);
    let sub_font_val: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));

    let style_row = Box::builder().orientation(Orientation::Horizontal).spacing(16).build();
    let sub_bold_chk = gtk::CheckButton::with_label(if is_ar { "عريض (Bold)" } else { "Bold" });
    let sub_italic_chk = gtk::CheckButton::with_label(if is_ar { "مائل (Italic)" } else { "Italic" });
    style_row.append(&sub_bold_chk);
    style_row.append(&sub_italic_chk);

    let sub_outline_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec![
            "حدود النص (Outline): افتراضي (تنسيق الملف)",
            "0 — بدون حدود (0px - None)",
            "1 — حدود خفيفة (1px - Subtle)",
            "2 — حدود قياسية واضحة (2px - Standard)",
            "3 — حدود سميكة (3px - Thick)",
            "4 — حدود عريضة جداً (4px - Extra Thick)",
            "5 — خلفية صندوق أسود معتم (Black Box)",
        ]
    } else {
        vec![
            "Text Outline: Default (File Style)",
            "0 — No Outline (0px)",
            "1 — Subtle Outline (1px)",
            "2 — Standard Clear Outline (2px)",
            "3 — Thick Outline (3px)",
            "4 — Extra Thick Outline (4px)",
            "5 — Opaque Black Box Background",
        ]
    })), gtk::Expression::NONE);

    let sub_shadow_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec![
            "ظل النص (Shadow): افتراضي (تنسيق الملف)",
            "0 — بدون ظل (0px - None)",
            "1 — ظل خفيف (1px - Soft)",
            "2 — ظل متوسط واضح (2px - Medium)",
            "3 — ظل عميق (3px - Deep)",
            "4 — ظل بارز جداً (4px - Heavy)",
        ]
    } else {
        vec![
            "Text Shadow: Default (File Style)",
            "0 — No Shadow (0px)",
            "1 — Soft Shadow (1px)",
            "2 — Medium Clear Shadow (2px)",
            "3 — Deep Shadow (3px)",
            "4 — Heavy Shadow (4px)",
        ]
    })), gtk::Expression::NONE);

    let sub_delay = Entry::builder().placeholder_text(if is_ar { "تقديم/تأخير بالثواني (1.5 أو -2)" } else { "Offset in sec (1.5 or -2)" }).build();
    let sub_lang = Entry::builder().placeholder_text(if is_ar { "رمز اللغة (ara / eng)" } else { "Language code (ara / eng)" }).build();
    sub_box.append(&hb_bar);
    sub_box.append(&tracks_list_box); sub_box.append(&sub_row); sub_box.append(&sub_en); sub_box.append(&sub_mode);
    sub_box.append(&sub_font_dd); sub_box.append(&style_row);
    sub_box.append(&sub_size); sub_box.append(&sub_col); sub_box.append(&sub_outline_dd); sub_box.append(&sub_shadow_dd);
    sub_box.append(&sub_delay); sub_box.append(&sub_lang);
    for w in [&sub_mode, &sub_font_dd, &sub_size, &sub_col, &sub_outline_dd, &sub_shadow_dd] { w.set_size_request(110, -1); }
    view_stack.add_titled_with_icon(&wrap_in_scroll(&sub_box), Some("subtitles"), if is_ar { "الترجمة" } else { "Subtitles" }, "media-view-subtitles-symbolic");
    let scan_tracks_fn: Rc<dyn Fn()> = {
        let (tlb, tcs, sel_f, late_refresh) = (tracks_list_box.clone(), track_checks.clone(), selected_file.clone(), late_refresh.clone());
        Rc::new(move || {
            while let Some(child) = tlb.first_child() { tlb.remove(&child); }
            tcs.borrow_mut().clear();
            if let Some(ref path) = *sel_f.borrow() {
                let trs = probe_sub_tracks(path, is_arabic_system());
                let real_tracks: Vec<&String> = trs.iter().skip(3).collect();
                if real_tracks.is_empty() {
                    let lbl = Label::new(Some(if is_arabic_system() { "لا توجد مسارات ترجمة داخلية في هذا الفيديو" } else { "No internal subtitle tracks found in this video" }));
                    lbl.set_xalign(0.0);
                    tlb.append(&lbl);
                } else {
                    for tr in real_tracks {
                        let cb = gtk::CheckButton::with_label(tr);
                        cb.set_active(false);
                        let lr_cb = late_refresh.clone();
                        cb.connect_toggled(move |_| {
                            if let Some(ref f) = *lr_cb.borrow() { f(); }
                        });
                        tlb.append(&cb);
                        tcs.borrow_mut().push(cb);
                    }
                }
            }
        })
    };

    let sc_on_change = scan_tracks_fn.clone();
    output_name_entry.connect_changed(move |_| { sc_on_change(); });
    let sc_on_btn = scan_tracks_fn.clone();
    hb_scan_btn.connect_clicked(move |_| { sc_on_btn(); });

    let (tcs_all, lr_all) = (track_checks.clone(), late_refresh.clone());
    hb_all_btn.connect_clicked(move |_| {
        for cb in tcs_all.borrow().iter() { cb.set_active(true); }
        if let Some(ref f) = *lr_all.borrow() { f(); }
    });
    let (tcs_none, lr_none) = (track_checks.clone(), late_refresh.clone());
    hb_none_btn.connect_clicked(move |_| {
        for cb in tcs_none.borrow().iter() { cb.set_active(false); }
        if let Some(ref f) = *lr_none.borrow() { f(); }
    });

    // --- Tab 4: Filters & Flags ---
    let filters_box = make_tab_box();
    let vf_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let vf_dropdown = make_dropdown(&caps.video_filters, true);
    vf_dropdown.set_hexpand(true);
    vf_dropdown.set_size_request(110, -1);
    let vf_help_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("dialog-information-symbolic").label(if is_arabic_system() { "شرح الفلتر" } else { "Filter Help" }).build()).build();
    let add_vf_btn = Button::with_label((if is_arabic_system() { "+ إضافة" } else { "+ Add" }));
    vf_row.append(&vf_dropdown);
    vf_row.append(&vf_help_btn);
    vf_row.append(&add_vf_btn);

    let vf_chain_entry = Entry::builder()
        .placeholder_text((if is_arabic_system() { "سلسلة فلاتر الفيديو (-vf) مثال: scale=1920:1080,hflip" } else { "Video filter chain (-vf) e.g. scale=1920:1080,hflip" }))
        .build();

    let af_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let af_dropdown = make_dropdown(&caps.audio_filters, true);
    af_dropdown.set_hexpand(true);
    let af_help_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("dialog-information-symbolic").label(if is_arabic_system() { "شرح الفلتر" } else { "Filter Help" }).build()).build();
    let add_af_btn = Button::with_label((if is_arabic_system() { "+ إضافة" } else { "+ Add" }));
    af_row.append(&af_dropdown);
    af_row.append(&af_help_btn);
    af_row.append(&add_af_btn);

    let af_chain_entry = Entry::builder()
        .placeholder_text((if is_arabic_system() { "سلسلة فلاتر الصوت (-af) مثال: volume=1.5,loudnorm" } else { "Audio filter chain (-af) e.g. volume=1.5,loudnorm" }))
        .build();

    let extra_global_args = Entry::builder()
        .placeholder_text((if is_arabic_system() { "وسائط عامة إضافية (مثال: -ss 00:01:00 -t 30)" } else { "Extra global flags (e.g. -ss 00:01:00 -t 30)" }))
        .build();

    let (vf_dd_c, vf_en_c) = (vf_dropdown.clone(), vf_chain_entry.clone());
    add_vf_btn.connect_clicked(move |_| {
        let name = get_dropdown_text(&vf_dd_c, "");
        if !name.is_empty() {
            let cur = vf_en_c.text().to_string();
            let next = if cur.trim().is_empty() { name } else { format!("{},{}", cur, name) };
            vf_en_c.set_text(&next);
        }
    });

    let (af_dd_c, af_en_c) = (af_dropdown.clone(), af_chain_entry.clone());
    add_af_btn.connect_clicked(move |_| {
        let name = get_dropdown_text(&af_dd_c, "");
        if !name.is_empty() {
            let cur = af_en_c.text().to_string();
            let next = if cur.trim().is_empty() { name } else { format!("{},{}", cur, name) };
            af_en_c.set_text(&next);
        }
    });

    filters_box.append(&build_quick_presets_box(&vf_chain_entry, &pix_dd));
    filters_box.append(&Label::new(Some((if is_arabic_system() { "فلاتر الفيديو المتاحة:" } else { "Available Video Filters:" }))));
    filters_box.append(&vf_row);
    filters_box.append(&vf_chain_entry);
    filters_box.append(&Label::new(Some((if is_arabic_system() { "فلاتر الصوت المتاحة:" } else { "Available Audio Filters:" }))));
    filters_box.append(&af_row);
    filters_box.append(&af_chain_entry);
    filters_box.append(&Label::new(Some((if is_arabic_system() { "وسائط إضافية حرة:" } else { "Custom Global Flags:" }))));
    filters_box.append(&extra_global_args);
    view_stack.add_titled_with_icon(&wrap_in_scroll(&filters_box), Some("filters"), (if is_arabic_system() { "الفلاتر والأوامر" } else { "Filters & Flags" }), "preferences-other-symbolic");

    // --- CLI Help Dialogs ---
    for (btn, dd, topic) in [
        (&format_help_btn, &format_dropdown, "muxer"),
        (&video_help_btn, &video_dropdown, "encoder"),
        (&audio_help_btn, &audio_dropdown, "encoder"),
        (&vf_help_btn, &vf_dropdown, "filter"),
        (&af_help_btn, &af_dropdown, "filter"),
    ] {
        let win_w = window.downgrade();
        let dd_c = dd.clone();
        btn.connect_clicked(move |_| {
            if let Some(win) = win_w.upgrade() {
                let raw_name = get_dropdown_text(&dd_c, "");
                let clean_name = raw_name.split(" (").next().unwrap_or(&raw_name).trim().to_string();
                let help_txt = get_ffmpeg_help(topic, &clean_name);
                show_help_dialog(&win, &format!("{}: {}", if is_ar { "خيارات" } else { "Options" }, clean_name), &help_txt);
            }
        });
    }

    // --- Tab 6: Images Studio ---
    let img_box = make_tab_box();
    let img_file: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let img_batch_dir: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let img_top_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let img_sel_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("document-open-symbolic").label(if is_ar { "اختر صورة للتعديل" } else { "Select Image" }).build()).build();
    img_sel_btn.set_hexpand(true);
    let img_batch_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("folder-open-symbolic").label(if is_ar { "تحويل مجلد صور كامل (Batch)" } else { "Batch Convert Folder" }).build()).build();
    img_top_row.append(&img_sel_btn);
    img_top_row.append(&img_batch_btn);
    img_box.append(&img_top_row);

    let img_prev_card = Box::builder().orientation(Orientation::Vertical).spacing(8).css_classes(["card"]).build();
    let img_top_prev = Box::builder().orientation(Orientation::Horizontal).spacing(12).build();
    let img_pic = gtk::Picture::new();
    img_pic.set_size_request(220, 140);
    img_pic.set_can_shrink(true);
    let img_strip_box = Box::builder().orientation(Orientation::Horizontal).spacing(6).homogeneous(true).build();
    img_strip_box.set_visible(false);
    let mut img_strip_pics: Vec<gtk::Picture> = Vec::new();
    for _ in 0..5 {
        let sp = gtk::Picture::new();
        sp.set_size_request(96, 68);
        sp.set_can_shrink(true);
        img_strip_box.append(&sp);
        img_strip_pics.push(sp);
    }
    let img_info_lbl = Label::new(Some(if is_ar { "اختر صورة (PNG / JPG / WebP / AVIF / BMP / TIFF) لمعاينتها وتعديلها..." } else { "Select an image (PNG / JPG / WebP / AVIF / BMP / TIFF) to preview & convert..." }));
    img_info_lbl.set_wrap(true);
    img_info_lbl.set_hexpand(true);
    img_info_lbl.set_xalign(0.0);
    img_top_prev.append(&img_pic);
    img_top_prev.append(&img_info_lbl);
    img_prev_card.append(&img_strip_box);
    img_prev_card.append(&img_top_prev);
    img_box.append(&img_prev_card);

    let img_fmt_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec![
            "WebP (عصري وخفيف - موصى به)",
            "AVIF (أعلى ضغط وجودة)",
            "AVIF HDR 10-bit (BT.2020 + PQ)",
            "Radiance HDR (.hdr - ترميز hdr الأصلي)",
            "OpenEXR (.exr - نطاق ديناميكي عالٍ)",
            "JPEG / JPG (متوافق مع الجميع)",
            "PNG (بدون فقدان جودة + شفافية)",
            "BMP (غير مضغوط)",
            "TIFF (احترافي للطباعة)",
            "ICO (أيقونة 256×256)"
        ]
    } else {
        vec![
            "WebP (Modern & Lightweight)",
            "AVIF (Ultra Compression)",
            "AVIF HDR 10-bit (BT.2020 + PQ)",
            "Radiance HDR (.hdr - Native hdr Codec)",
            "OpenEXR (.exr - High Dynamic Range)",
            "JPEG / JPG (Universal)",
            "PNG (Lossless + Alpha)",
            "BMP (Uncompressed)",
            "TIFF (Print & Pro)",
            "ICO (Windows Icon 256x256)"
        ]
    })), gtk::Expression::NONE);

    let img_q_scale = gtk::Scale::with_range(Orientation::Horizontal, 10.0, 100.0, 5.0);
    img_q_scale.set_value(85.0);
    img_q_scale.set_draw_value(true);
    img_q_scale.set_value_pos(gtk::PositionType::Right);
    img_q_scale.set_size_request(150, -1);
    img_q_scale.set_valign(gtk::Align::Center);
    let img_q_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    img_fmt_dd.set_hexpand(true);
    img_q_row.append(&img_fmt_dd);
    img_q_row.append(&Label::new(Some(if is_ar { "الجودة (%):" } else { "Quality (%):" })));
    img_q_row.append(&img_q_scale);

    let img_size_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec!["الأبعاد الأصلية (بدون تغيير)", "4K (عرض 3840px)", "Full HD (عرض 1920px)", "HD (عرض 1280px)", "نصف الحجم (50%)", "ربع الحجم (25%)", "مخصص (أدخل العرض/الارتفاع)"]
    } else {
        vec!["Original Size (No Resize)", "4K (3840px width)", "Full HD (1920px width)", "HD (1280px width)", "Half Size (50%)", "Quarter Size (25%)", "Custom (Enter W / H)"]
    })), gtk::Expression::NONE);
    let img_w_entry = Entry::builder().placeholder_text(if is_ar { "العرض (مثال: 1920 أو -2)" } else { "Width (e.g. 1920 or -2)" }).build();
    let img_h_entry = Entry::builder().placeholder_text(if is_ar { "الارتفاع (مثال: 1080 أو -2)" } else { "Height (e.g. 1080 or -2)" }).build();
    let img_wh_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).homogeneous(true).build();
    img_wh_row.append(&img_w_entry);
    img_wh_row.append(&img_h_entry);
    img_wh_row.set_visible(false);

    let img_rot_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec!["التدوير والقلب: بدون تغيير", "تدوير 90° يمين", "تدوير 90° يسار", "تدوير 180°", "قلب أفقي (مرآة)", "قلب عمودي"]
    } else {
        vec!["Rotate / Flip: None", "Rotate 90° Clockwise", "Rotate 90° Counter-Clockwise", "Rotate 180°", "Flip Horizontal", "Flip Vertical"]
    })), gtk::Expression::NONE);

    let img_fx_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec!["تحسين الألوان: بدون فلتر", "زيادة الحدة والوضوح (Sharpen)", "تحسين التباين والسطوع (Contrast+)", "أبيض وأسود كلاسيكي (Grayscale)", "ألوان دافئة سينمائية (Warm)"]
    } else {
        vec!["Color Enhance: None", "Sharpen Details", "Boost Contrast & Brightness", "Classic Grayscale", "Warm Cinematic Tone"]
    })), gtk::Expression::NONE);

    img_box.append(&img_q_row);
    let img_tr_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).homogeneous(true).build();
    img_tr_row.append(&img_size_dd);
    img_tr_row.append(&img_rot_dd);
    img_tr_row.append(&img_fx_dd);
    let status_label = Label::new(Some((if is_arabic_system() { "جاهز للعمل" } else { "Ready" })));
    status_label.set_wrap(true);
    img_box.append(&img_tr_row);
    img_box.append(&img_wh_row);

    let m2v_sep = gtk::Separator::new(Orientation::Horizontal);
    m2v_sep.set_margin_top(10);
    img_box.append(&m2v_sep);

    let m2v_lbl = make_section_heading("video-x-generic-symbolic", if is_ar { "دمج الصور والفريمات إلى فيديو (Merge Images / Frames into Video)" } else { "Merge Images / Frames into Video" });
    img_box.append(&m2v_lbl);

    let m2v_files: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let m2v_audio: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let m2v_out_dir: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let m2v_child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));

    let align_btn_start = |btn: &Button| {
        if let Some(child) = btn.child() {
            if let Ok(lbl) = child.downcast::<Label>() {
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            }
        }
    };

    let m2v_src_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let m2v_folder_btn = make_icon_btn("folder-open-symbolic", if is_ar { "اختر مجلد الفريمات" } else { "Select Frames Folder" });
    m2v_folder_btn.set_hexpand(true);
    let m2v_files_btn = make_icon_btn("image-x-generic-symbolic", if is_ar { "اختر صوراً محددة" } else { "Select Multiple Images" });
    m2v_files_btn.set_hexpand(true);
    let m2v_clr_btn = Button::from_icon_name("user-trash-symbolic");
    m2v_src_row.append(&m2v_folder_btn);
    m2v_src_row.append(&m2v_files_btn);
    m2v_src_row.append(&m2v_clr_btn);
    img_box.append(&m2v_src_row);

    let m2v_info_lbl = Label::builder()
        .label(if is_ar { "لم يتم اختيار صور بعد (يدعم PNG, JPG, WebP, AVIF, BMP)" } else { "No images selected yet (supports PNG, JPG, WebP, AVIF, BMP)" })
        .xalign(0.0).wrap(true).build();
    img_box.append(&m2v_info_lbl);

    let m2v_opts_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).homogeneous(true).build();
    let m2v_fps_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec!["30 FPS (فيديو قياسي)", "60 FPS (فيديو ناعم 60 إطار)", "24 FPS (سينمائي)", "15 FPS (أنميشن / تايم لابس)", "1 FPS (عرض شرائح — 1 ثانية/صورة)", "0.33 FPS (عرض شرائح — 3 ثوانٍ/صورة)", "مخصص (أدخل عدد الفريمات FPS)"]
    } else {
        vec!["30 FPS (Standard Video)", "60 FPS (Smooth 60fps)", "24 FPS (Cinema)", "15 FPS (Animation / Timelapse)", "1 FPS (Slideshow — 1 sec/image)", "0.33 FPS (Slideshow — 3 sec/image)", "Custom (Enter FPS)"]
    })), gtk::Expression::NONE);
    let m2v_custom_fps_en = Entry::builder().placeholder_text(if is_ar { "أدخل عدد الفريمات (مثال: 18 أو 23.976)" } else { "Enter custom FPS (e.g. 18, 23.976)" }).build();
    m2v_custom_fps_en.set_visible(false);

    let m2v_res_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec!["الأبعاد: 1920x1080 (Full HD — ملء الشاشة 16:9)", "الأبعاد: 1920x1080 (Full HD — مع حواف 4:3)", "الأبعاد: 3840x2160 (4K UHD — ملء الشاشة 16:9)", "الأبعاد: 1280x720 (HD — ملء الشاشة 16:9)", "الأبعاد: أصلية حسب أول صورة"]
    } else {
        vec!["Size: 1920x1080 (Full HD — 16:9 Fill)", "Size: 1920x1080 (Full HD — Keep Aspect)", "Size: 3840x2160 (4K UHD — 16:9 Fill)", "Size: 1280x720 (HD — 16:9 Fill)", "Size: Original (First Image)"]
    })), gtk::Expression::NONE);
    m2v_opts_row.append(&m2v_fps_dd);
    m2v_opts_row.append(&m2v_res_dd);
    img_box.append(&m2v_opts_row);
    img_box.append(&m2v_custom_fps_en);

    let m2v_aud_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let m2v_aud_btn = make_icon_btn("audio-x-generic-symbolic", if is_ar { "صوت اختياري: بدون" } else { "Optional Audio: None" });
    m2v_aud_btn.set_hexpand(true);
    align_btn_start(&m2v_aud_btn);
    let m2v_aud_clr = Button::from_icon_name("user-trash-symbolic");
    m2v_aud_row.append(&m2v_aud_btn);
    m2v_aud_row.append(&m2v_aud_clr);
    img_box.append(&m2v_aud_row);

    let m2v_mid_sep = gtk::Separator::new(Orientation::Horizontal);
    m2v_mid_sep.set_margin_top(4);
    m2v_mid_sep.set_margin_bottom(4);
    img_box.append(&m2v_mid_sep);

    let m2v_hw_dd = DropDown::new(Some(StringList::new(&if is_ar {
        vec!["[GPU] الترميز: تلقائي كرت الشاشة (GPU Auto)", "🎮 VAAPI (كرت AMD / Intel على لينكس)", "🌋 Vulkan Video (كرت الشاشة)", "[NVIDIA] NVENC (كرت NVIDIA)", "[Intel] Intel QSV (معالج/كرت إنتل)", "[AMD] AMD AMF (ويندوز)", "[CPU] المعالج (CPU libx264)"]
    } else {
        vec!["[GPU] Encoder: GPU Auto (Recommended)", "🎮 VAAPI (AMD / Intel Linux GPU)", "🌋 Vulkan Video (GPU)", "[NVIDIA] NVENC (NVIDIA GPU)", "[Intel] Intel QSV (Intel GPU)", "[AMD] AMD AMF (Windows GPU)", "[CPU] CPU (libx264)"]
    })), gtk::Expression::NONE);
    m2v_hw_dd.set_hexpand(true);
    img_box.append(&m2v_hw_dd);

    let m2v_act_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
    let m2v_out_btn = make_icon_btn("folder-open-symbolic", if is_ar { "اختر مجلد الإخراج (إلزامي)" } else { "Select Output Folder (Required)" });
    m2v_out_btn.set_hexpand(true);
    align_btn_start(&m2v_out_btn);
    let m2v_out_clr = Button::from_icon_name("user-trash-symbolic");
    let m2v_pb = ProgressBar::builder().show_text(true).build();
    m2v_pb.add_css_class("studio-progress");
    m2v_pb.set_size_request(135, -1);
    m2v_pb.set_valign(gtk::Align::Center);
    let m2v_run_btn = make_icon_btn("media-playback-start-symbolic", if is_ar { "دمج الصور إلى فيديو" } else { "Merge to Video" });
    m2v_run_btn.add_css_class("suggested-action");
    let m2v_cancel_btn = make_icon_btn("process-stop-symbolic", if is_ar { "إيقاف" } else { "Cancel" });
    m2v_cancel_btn.set_sensitive(false);
    m2v_act_row.append(&m2v_out_btn);
    m2v_act_row.append(&m2v_out_clr);
    m2v_act_row.append(&m2v_pb);
    m2v_act_row.append(&m2v_run_btn);
    m2v_act_row.append(&m2v_cancel_btn);
    img_box.append(&m2v_act_row);
    fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
        let mut out = Vec::new();
        let (mut num, mut txt) = (String::new(), String::new());
        for ch in s.chars() {
            if ch.is_ascii_digit() {
                if !txt.is_empty() { out.push((0, 0, txt.to_lowercase())); txt.clear(); }
                num.push(ch);
            } else {
                if !num.is_empty() { out.push((1, num.parse::<u64>().unwrap_or(0), String::new())); num.clear(); }
                txt.push(ch);
            }
        }
        if !txt.is_empty() { out.push((0, 0, txt.to_lowercase())); }
        if !num.is_empty() { out.push((1, num.parse::<u64>().unwrap_or(0), String::new())); }
        out
    }

    { let c_en = m2v_custom_fps_en.clone(); m2v_fps_dd.connect_selected_notify(move |dd| c_en.set_visible(dd.selected() == 6)); }

    {
        let (wf, mf, il) = (window.downgrade(), m2v_files.clone(), m2v_info_lbl.clone());
        m2v_folder_btn.connect_clicked(move |_| {
            if let Some(w) = wf.upgrade() {
                let (mf2, il2) = (mf.clone(), il.clone());
                FileDialog::builder().build().select_folder(Some(&w), gio::Cancellable::NONE, move |res| {
                    if let Ok(folder) = res { if let Some(dir_path) = folder.path() {
                        let mut imgs: Vec<PathBuf> = std::fs::read_dir(&dir_path).ok().into_iter().flatten()
                            .filter_map(|e| e.ok().map(|x| x.path()))
                            .filter(|p| p.extension().and_then(|e| e.to_str()).map(|ext| matches!(ext.to_lowercase().as_str(), "png"|"jpg"|"jpeg"|"webp"|"bmp"|"avif"|"tif"|"tiff")).unwrap_or(false))
                            .collect();
                        imgs.sort_by_key(|p| natural_key(&p.file_name().unwrap_or_default().to_string_lossy()));
                        let cnt = imgs.len();
                        *mf2.borrow_mut() = imgs;
                        il2.set_text(&if is_arabic_system() { format!("✅ تم العثور على {} صورة: {}", cnt, dir_path.display()) } else { format!("✅ Found {} images: {}", cnt, dir_path.display()) });
                    }}
                });
            }
        });
    }

    {
        let (wf, mf, il) = (window.downgrade(), m2v_files.clone(), m2v_info_lbl.clone());
        m2v_files_btn.connect_clicked(move |_| {
            if let Some(w) = wf.upgrade() {
                let (mf2, il2) = (mf.clone(), il.clone());
                FileDialog::builder().build().open_multiple(Some(&w), gio::Cancellable::NONE, move |res| {
                    if let Ok(list) = res {
                        let mut imgs = Vec::new();
                        for i in 0..list.n_items() { if let Some(f) = list.item(i).and_then(|o| o.downcast::<gio::File>().ok()) { if let Some(p) = f.path() { imgs.push(p); } } }
                        let cnt = imgs.len();
                        *mf2.borrow_mut() = imgs;
                        il2.set_text(&if is_arabic_system() { format!("✅ تم اختيار {} صورة محددة", cnt) } else { format!("✅ Selected {} images", cnt) });
                    }
                });
            }
        });
    }

    { let (mf, il) = (m2v_files.clone(), m2v_info_lbl.clone()); m2v_clr_btn.connect_clicked(move |_| { mf.borrow_mut().clear(); il.set_text(if is_arabic_system() { "تم المسح" } else { "Cleared" }); }); }

    {
        let (wf, ma, ab) = (window.downgrade(), m2v_audio.clone(), m2v_aud_btn.clone());
        m2v_aud_btn.connect_clicked(move |_| {
            if let Some(w) = wf.upgrade() {
                let (ma2, ab2) = (ma.clone(), ab.clone());
                FileDialog::builder().build().open(Some(&w), gio::Cancellable::NONE, move |res| {
                    if let Ok(f) = res { if let Some(p) = f.path() { let name = p.file_name().unwrap_or_default().to_string_lossy().to_string(); *ma2.borrow_mut() = Some(p); ab2.set_label(&format!("{}", name)); } }
                });
            }
        });
        let (ma3, ab3) = (m2v_audio.clone(), m2v_aud_btn.clone());
        m2v_aud_clr.connect_clicked(move |_| { *ma3.borrow_mut() = None; ab3.set_label(if is_arabic_system() { "صوت اختياري: بدون" } else { "Optional Audio: None" }); });
    }

    {
        let (wf, mo, ob) = (window.downgrade(), m2v_out_dir.clone(), m2v_out_btn.clone());
        m2v_out_btn.connect_clicked(move |_| {
            if let Some(w) = wf.upgrade() {
                let (mo2, ob2) = (mo.clone(), ob.clone());
                FileDialog::builder().build().select_folder(Some(&w), gio::Cancellable::NONE, move |res| {
                    if let Ok(f) = res { if let Some(p) = f.path() { let disp = p.to_string_lossy().to_string(); *mo2.borrow_mut() = Some(p); ob2.set_label(&format!("{}", disp)); } }
                });
            }
        });
        let (mo3, ob3) = (m2v_out_dir.clone(), m2v_out_btn.clone());
        m2v_out_clr.connect_clicked(move |_| { *mo3.borrow_mut() = None; ob3.set_label(if is_arabic_system() { "اختر مجلد الإخراج (إلزامي)" } else { "Select Output Folder (Required)" }); });
    }

    {
        let (ch_c, il_c, rb_c, cb_c, pb_c) = (m2v_child.clone(), m2v_info_lbl.clone(), m2v_run_btn.clone(), m2v_cancel_btn.clone(), m2v_pb.clone());
        m2v_cancel_btn.connect_clicked(move |_| {
            if let Ok(mut g) = ch_c.lock() { if let Some(mut c) = g.take() { let _ = c.kill(); } }
            cb_c.set_sensitive(false); cb_c.remove_css_class("destructive-action");
            rb_c.set_sensitive(true); pb_c.set_fraction(0.0);
            il_c.set_text(if is_arabic_system() { "تم إيقاف عملية الدمج." } else { "Merge cancelled." });
        });
    }
    {
        let (mf, mo, ma, fps_d, cfps_e, res_d, hw_d, il, vencs, ch_arc, cbtn, pb_w, ob_w, st_w) = (
            m2v_files.clone(), m2v_out_dir.clone(), m2v_audio.clone(), m2v_fps_dd.clone(), m2v_custom_fps_en.clone(),
            m2v_res_dd.clone(), m2v_hw_dd.clone(), m2v_info_lbl.clone(), caps.video_encoders.clone(),
            m2v_child.clone(), m2v_cancel_btn.clone(), m2v_pb.clone(), m2v_out_btn.clone(), status_label.clone()
        );
        m2v_run_btn.connect_clicked(move |btn| {
            let imgs = mf.borrow().clone();
            if imgs.is_empty() {
                let msg = if is_arabic_system() { "⚠️ اختر مجلد فريمات أو صوراً أولاً!" } else { "⚠️ Please select frames or images first!" };
                il.set_text(msg); st_w.set_text(msg); return;
            }
            let Some(out_dir) = mo.borrow().clone() else {
                let msg = if is_arabic_system() { "⚠️ يجب اختيار مجلد الإخراج أولاً!" } else { "⚠️ Please select an output folder first!" };
                il.set_text(msg); st_w.set_text(msg);
                ob_w.add_css_class("destructive-action");
                let ob_tmp = ob_w.clone();
                glib::timeout_add_local_once(Duration::from_secs(2), move || ob_tmp.remove_css_class("destructive-action"));
                return;
            };
            let (fps_str, dur_sec, fps_num) = match fps_d.selected() {
                1 => ("60".to_string(), 1.0 / 60.0, 60.0), 2 => ("24".to_string(), 1.0 / 24.0, 24.0), 3 => ("15".to_string(), 1.0 / 15.0, 15.0),
                4 => ("1".to_string(), 1.0, 1.0), 5 => ("1/3".to_string(), 3.0, 1.0 / 3.0),
                6 => { let v: f64 = cfps_e.text().trim().parse().unwrap_or(30.0); let sf = if v > 0.0 { v } else { 30.0 }; (format!("{}", sf), 1.0 / sf, sf) }
                _ => ("30".to_string(), 1.0 / 30.0, 30.0),
            };
            let vf_str = match res_d.selected() {
                0 => "scale=1920:1080:flags=lanczos,setsar=1,format=yuv420p",
                1 => "scale=1920:1080:force_original_aspect_ratio=decrease:flags=lanczos,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p",
                2 => "scale=3840:2160:flags=lanczos,setsar=1,format=yuv420p",
                3 => "scale=1280:720:flags=lanczos,setsar=1,format=yuv420p",
                _ => "scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=lanczos,format=yuv420p",
            };
            let total_frames = (imgs.len() as f64 * dur_sec * fps_num).max(1.0);
            let mut out_path = out_dir.join("merged_frames_video.mp4");
            let mut idx = 1u32;
            while out_path.exists() { out_path = out_dir.join(format!("merged_frames_video({}).mp4", idx)); idx += 1; }
            let list_path = std::env::temp_dir().join(format!("ffmpeg_studio_m2v_{}.txt", std::process::id()));
            let mut txt = String::from("ffconcat version 1.0\n");
            for p in &imgs {
                let esc = p.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
                txt.push_str(&format!("file '{}'\nduration {:.6}\n", esc, dur_sec));
            }
            if let Some(last) = imgs.last() {
                let esc = last.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
                txt.push_str(&format!("file '{}'\n", esc));
            }
            if let Err(e) = std::fs::write(&list_path, txt) { il.set_text(&format!("[X] Error: {}", e)); return; }
            let vcodec = match hw_d.selected() {
                1 => "h264_vaapi", 2 => "h264_vulkan", 3 => "h264_nvenc", 4 => "h264_qsv", 5 => "h264_amf", 6 => "libx264",
                _ => ["h264_nvenc", "h264_qsv", "h264_vaapi", "h264_vulkan", "h264_amf"].iter().find(|c| vencs.iter().any(|v| v.starts_with(*c))).copied().unwrap_or("libx264"),
            };
            let aud_opt = ma.borrow().clone();
            let (out_str, list_str) = (out_path.to_string_lossy().to_string(), list_path.to_string_lossy().to_string());
            let (b_clone, cb_clone, il_clone, ch_bg, pb_clone) = (btn.clone(), cbtn.clone(), il.clone(), ch_arc.clone(), pb_w.clone());
            b_clone.set_sensitive(false); cb_clone.set_sensitive(true); cb_clone.add_css_class("destructive-action");
            pb_clone.set_fraction(0.02);
            il_clone.set_text(&if is_arabic_system() { format!("⏳ جاري الدمج ({})...", vcodec) } else { format!("⏳ Merging ({})...", vcodec) });

            enum M2vMsg { Prog(f64), Done(Result<String, String>) }
            let (tx, rx) = mpsc::channel::<M2vMsg>();
            std::thread::spawn(move || {
                let mut cmd = new_std_cmd("ffmpeg");
                cmd.args(["-y", "-threads", "4", "-progress", "pipe:1", "-nostats"]);
                if vcodec == "h264_vaapi" { cmd.args(["-vaapi_device", &detect_best_discrete_vaapi_device()]); }
                else if vcodec == "h264_vulkan" { cmd.args(["-init_hw_device", "vulkan=vk:0", "-filter_hw_device", "vk"]); }
                cmd.args(["-f", "concat", "-safe", "0", "-i", &list_str]);
                if let Some(ref ap) = aud_opt { cmd.args(["-i", &ap.to_string_lossy()]); }
                let full_vf = if vcodec == "h264_vaapi" || vcodec == "h264_vulkan" { format!("{},format=nv12,hwupload", vf_str) } else { vf_str.to_string() };
                cmd.args(["-vf", &full_vf, "-r", &fps_str, "-c:v", vcodec]);
                match vcodec {
                    "h264_vaapi" | "h264_vulkan" => { cmd.args(["-qp", "20"]); }
                    "h264_nvenc" => { cmd.args(["-preset", "p4", "-cq", "20"]); }
                    "h264_qsv" => { cmd.args(["-global_quality", "20"]); }
                    "h264_amf" => { cmd.args(["-quality", "balanced", "-qp_i", "20", "-qp_p", "20"]); }
                    _ => { cmd.args(["-crf", "20", "-preset", "medium"]); }
                }
                if aud_opt.is_some() { cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]); }
                cmd.arg(&out_str).stdout(Stdio::piped()).stderr(Stdio::piped());
                match cmd.spawn() {
                    Ok(mut child) => {
                        if let Some(so) = child.stdout.take() {
                            let tx_p = tx.clone();
                            std::thread::spawn(move || {
                                for line in BufReader::new(so).lines().map_while(Result::ok) {
                                    if let Some(f_str) = line.strip_prefix("frame=") {
                                        if let Ok(fn_num) = f_str.trim().parse::<f64>() {
                                            let _ = tx_p.send(M2vMsg::Prog((fn_num / total_frames).clamp(0.0, 0.99)));
                                        }
                                    }
                                }
                            });
                        }
                        if let Ok(mut g) = ch_bg.lock() { *g = Some(child); }
                        let out_res = loop {
                            std::thread::sleep(Duration::from_millis(120));
                            let mut g = match ch_bg.lock() { Ok(g) => g, Err(_) => break Err("Lock error".into()) };
                            if let Some(ref mut c) = *g {
                                match c.try_wait() {
                                    Ok(Some(st)) => {
                                        let mut err_txt = String::new();
                                        if let Some(mut se) = c.stderr.take() { let _ = se.read_to_string(&mut err_txt); }
                                        *g = None;
                                        if st.success() { break Ok(out_str); }
                                        else { break Err(err_txt.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Stopped").to_string()); }
                                    }
                                    Ok(None) => {}
                                    Err(e) => { *g = None; break Err(e.to_string()); }
                                }
                            } else { break Err(if is_arabic_system() { "تم الإيقاف" } else { "Cancelled" }.into()); }
                        };
                        let _ = std::fs::remove_file(&list_str);
                        let _ = tx.send(M2vMsg::Done(out_res));
                    }
                    Err(e) => { let _ = std::fs::remove_file(&list_str); let _ = tx.send(M2vMsg::Done(Err(e.to_string()))); }
                }
            });

            glib::timeout_add_local(Duration::from_millis(100), move || {
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        M2vMsg::Prog(r) => { pb_clone.set_fraction(r); pb_clone.set_text(Some(&format!("{:.0}%", r * 100.0))); }
                        M2vMsg::Done(r) => {
                            b_clone.set_sensitive(true); cb_clone.set_sensitive(false); cb_clone.remove_css_class("destructive-action");
                            match r {
                                Ok(saved) => {
                                    pb_clone.set_fraction(1.0); pb_clone.set_text(Some("100%"));
                                    il_clone.set_text(&if is_arabic_system() { format!("✅ تم إنشاء الفيديو بنجاح: {}", saved) } else { format!("✅ Video created successfully: {}", saved) });
                                }
                                Err(err) => { pb_clone.set_fraction(0.0); il_clone.set_text(&format!("ℹ️ {}", err)); }
                            }
                            return glib::ControlFlow::Break;
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        });
    }

    view_stack.add_titled_with_icon(&wrap_in_scroll(&img_box), Some("images"), if is_ar { "الصور" } else { "Images" }, "image-x-generic-symbolic");

    // --- Bottom Action Bar ---
    let bottom_box = Box::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .margin_top(8)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();

    let cmd_entry = Entry::builder()
        .placeholder_text((if is_arabic_system() { "معاينة أمر ffmpeg الكامل (يمكنك تعديله يدوياً قبل التشغيل)" } else { "Live ffmpeg command preview (editable before running)" }))
        .build();
    let progress_bar = ProgressBar::builder().show_text(true).build();
    progress_bar.add_css_class("studio-progress");
    if let Some(display) = gdk::Display::default() {
        let pb_css = gtk::CssProvider::new();
        pb_css.load_from_data(
            "progressbar.studio-progress > text { font-size: 15px; font-weight: 800; color: @window_fg_color; opacity: 1.0; margin-bottom: 4px; } \
             progressbar.studio-progress > trough, progressbar.studio-progress > trough > progress { min-height: 10px; border-radius: 5px; }"
        );
        gtk::style_context_add_provider_for_display(&display, &pb_css, gtk::STYLE_PROVIDER_PRIORITY_USER);
    }

    let buttons_row = Box::builder().orientation(Orientation::Horizontal).spacing(5).halign(gtk::Align::Center).build();
    let build_cmd_btn = Button::builder().child(&adw::ButtonContent::builder().icon_name("view-refresh-symbolic").label(if is_arabic_system() { "تحديث الأمر من الحقول" } else { "Refresh Command" }).build()).build();
    let convert_btn = make_icon_btn("media-playback-start-symbolic", if is_arabic_system() { "بدء التحويل" } else { "Start Encoding" });
    convert_btn.add_css_class("suggested-action");
    let cancel_btn = make_icon_btn("process-stop-symbolic", if is_arabic_system() { "إيقاف" } else { "Cancel" });
    cancel_btn.add_css_class("destructive-action");
    cancel_btn.set_sensitive(false);

    buttons_row.append(&build_cmd_btn);
    buttons_row.append(&convert_btn);
    let (ws, es, ms, szs, cls, outs, shds) = (window.downgrade(), sub_en.clone(), sub_mode.clone(), sub_size.clone(), sub_col.clone(), sub_outline_dd.clone(), sub_shadow_dd.clone());
    sub_sel_btn.connect_clicked(move |_| { if let Some(w) = ws.upgrade() { let (ec, mc, szc, clc, outc, shdc) = (es.clone(), ms.clone(), szs.clone(), cls.clone(), outs.clone(), shds.clone()); FileDialog::builder().build().open(Some(&w), gio::Cancellable::NONE, move |r| { if let Ok(f) = r { if let Some(p) = f.path() { let ps = p.to_string_lossy().to_string(); ec.set_text(&ps); if mc.selected()==0 { mc.set_selected(2); } if ps.to_lowercase().ends_with(".ass") { szc.set_selected(0); clc.set_selected(0); outc.set_selected(0); shdc.set_selected(0); } } } }); } });
    let (ec2, mc2) = (sub_en.clone(), sub_mode.clone()); sub_clr_btn.connect_clicked(move |_| { ec2.set_text(""); mc2.set_selected(0); });
    let open_dir_btn = make_icon_btn("folder-open-symbolic", if is_ar { "فتح المجلد" } else { "Open Folder" });
    let (so, oo) = (selected_file.clone(), output_name_entry.clone());
    open_dir_btn.connect_clicked(move |_| {
        let c = oo.text().trim().to_string();
        if !c.is_empty() {
            if std::path::Path::new(&c).is_dir() {
                open_dir(&std::path::Path::new(&c).join("dummy").to_string_lossy());
            } else {
                open_dir(&c);
            }
        } else if let Some(ref i) = *so.borrow() {
            open_dir(i);
        }
    });

    buttons_row.append(&cancel_btn);
    for b in [&build_cmd_btn, &convert_btn, &cancel_btn, &open_dir_btn] {
        b.set_valign(gtk::Align::Center);
    }
    buttons_row.append(&open_dir_btn);
    buttons_row.set_halign(gtk::Align::Start);
    status_label.set_hexpand(true);
    status_label.set_halign(gtk::Align::End);
    status_label.set_valign(gtk::Align::Center);
    status_label.set_wrap(true);
    status_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    status_label.set_selectable(true);
    status_label.add_css_class("heading");
    let action_bar = Box::builder().orientation(Orientation::Horizontal).spacing(12).build();
    action_bar.append(&buttons_row);
    action_bar.append(&status_label);

    bottom_box.append(&Label::new(Some((if is_arabic_system() { "الأمر النهائي (ينفذ ما هو مكتوب هنا):" } else { "Final Command (executes exact text below):" }))));
    let cmd_row = Box::new(Orientation::Horizontal, 6);
    cmd_entry.set_hexpand(true);
    let copy_cmd_btn = make_icon_btn("edit-copy-symbolic", if is_arabic_system() { "نسخ" } else { "Copy" });
    copy_cmd_btn.set_tooltip_text(Some(if is_arabic_system() { "نسخ الأمر النهائي إلى الحافظة" } else { "Copy final FFmpeg command to clipboard" }));
    {
        let ce = cmd_entry.clone();
        let btn = copy_cmd_btn.clone();
        copy_cmd_btn.connect_clicked(move |_| {
            let text = ce.text();
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(text.as_str());
                btn.set_label(if is_arabic_system() { "✅ تم النسخ" } else { "✅ Copied" });
                let b = btn.clone();
                glib::timeout_add_local_once(Duration::from_secs(2), move || {
                    b.set_label(if is_arabic_system() { "نسخ" } else { "Copy" });
                });
            }
        });
    }
    cmd_row.append(&cmd_entry);
    cmd_row.append(&copy_cmd_btn);
    bottom_box.append(&cmd_row);
    bottom_box.append(&progress_bar);
    bottom_box.append(&action_bar);

    // --- Build FFmpeg Command Arguments ---
    let build_args = {
        let ts_en = trim_start_entry.clone();
        let te_en = trim_end_entry.clone();
        let sel = selected_file.clone();
        let fmt_dd = format_dropdown.clone();
        let out_en = output_name_entry.clone();
        let v_dd = video_dropdown.clone();
        let crf_en = crf_entry.clone();
        let vb_en = v_bitrate_entry.clone();
        let fps_en = fps_entry.clone();
        let pre_dd = preset_dropdown.clone();
        let ev_en = extra_v_args.clone();
        let a_dd = audio_dropdown.clone();
        let ab_dd = a_bitrate_dd.clone();
        let ab_en = a_bitrate_entry.clone();
        let ar_dd = sample_rate_dd.clone();
        let ar_en = sample_rate_entry.clone();
        let ac_dd = channels_dd.clone();
        let ac_en = channels_entry.clone();
        let vol_dd = volume_dd.clone();
        let vol_en = volume_custom_entry.clone();
        let ln_chk = loudnorm_chk.clone();
        let (atcs_d, asc_d) = (audio_track_checks.clone(), audio_select_chk.clone());
        let vf_en = vf_chain_entry.clone();
        let af_en = af_chain_entry.clone();
        let eg_en = extra_global_args.clone(); let ch_d = chroma_dd.clone(); let (px_d, tcs_d, s_en, s_md, s_sz, s_cl, s_out, s_shd, s_fnt, s_bld, s_itl, s_dl, s_lg) = (pix_dd.clone(), track_checks.clone(), sub_en.clone(), sub_mode.clone(), sub_size.clone(), sub_col.clone(), sub_outline_dd.clone(), sub_shadow_dd.clone(), sub_font_val.clone(), sub_bold_chk.clone(), sub_italic_chk.clone(), sub_delay.clone(), sub_lang.clone());

        move || -> Option<Vec<String>> {
            let input = sel.borrow().clone()?;
            let mut args = vec!["-y".to_string()];

            let eg = eg_en.text().to_string();
            if !eg.trim().is_empty() {
                args.extend(parse_shell_args(&eg));
            }

            let vc_pre = get_dropdown_text(&v_dd, "copy").split_whitespace().next().unwrap_or("copy").to_string();
            let is_cpu_enc = vc_pre != "copy" && !vc_pre.starts_with("none") && !is_known_hw_encoder(&vc_pre);
            let has_qsv = caps.video_encoders.iter().any(|v| v.contains("_qsv"));
            let no_cpu_vf = vf_en.text().trim().is_empty() && !(s_md.selected() == 1 && (!s_en.text().trim().is_empty() || tcs_d.borrow().iter().any(|c| c.is_active())));
            let want_10bit_raw = px_d.selected() == 1 || (px_d.selected() == 3 && is_source_10bit(&input)); let want_10bit_pre = want_10bit_raw && (!is_known_hw_encoder(&vc_pre) || test_hw_10bit_works(&vc_pre));
            let hw_ch_pre = ch_d.selected();
            let vf_pre_text = vf_en.text().trim().to_string();
            let only_vk_filters = !vf_pre_text.is_empty() && has_vulkan_gpu_filter(&vf_pre_text)
                && !(s_md.selected() == 1 && (!s_en.text().trim().is_empty() || tcs_d.borrow().iter().any(|c| c.is_active())));
            let is_vk_enc = vc_pre.ends_with("_vulkan");
            let vk_can_hwdec = is_vk_enc && (no_cpu_vf || (only_vk_filters && !vf_pre_text.to_lowercase().contains("libplacebo"))) && !want_10bit_pre && !is_source_10bit(&input) && test_vulkan_hwdec_works() && can_hw_decode_source(&input) && !eg.contains("-hwaccel");
            let has_placebo = is_vk_enc && vf_pre_text.to_lowercase().contains("libplacebo");
    let vk_zero_copy = is_vk_enc && (no_cpu_vf || (only_vk_filters && !has_placebo)) && !want_10bit_pre && !is_source_10bit(&input) && hw_ch_pre == 0 && vk_can_hwdec;
            let vaapi_zero_copy = cfg!(target_os = "linux") && vc_pre.ends_with("_vaapi") && no_cpu_vf && !want_10bit_pre && !is_source_10bit(&input) && hw_ch_pre == 0 && can_hw_decode_source(&input) && !eg.contains("-hwaccel");
            let nvenc_zero_copy = vc_pre.ends_with("_nvenc") && no_cpu_vf && can_hw_decode_source(&input) && !eg.contains("-hwaccel");
            if cfg!(target_os = "linux") && vc_pre.ends_with("_vaapi") && !eg.contains("-vaapi_device") {
                args.extend(["-vaapi_device".to_string(), detect_best_discrete_vaapi_device()]);
            }
            if is_vk_enc && !eg.contains("-init_hw_device") {
                let vk_dev = detect_best_vulkan_device();
                args.extend(["-init_hw_device".to_string(), format!("vulkan=vk:{}", vk_dev)]);
                if vk_zero_copy {
                    args.extend(["-hwaccel".to_string(), "vulkan".to_string(), "-hwaccel_output_format".to_string(), "vulkan".to_string()]);
                } else if vk_can_hwdec {
                    args.extend(["-hwaccel".to_string(), "vulkan".to_string()]);
                }
            } else if vaapi_zero_copy {
                args.extend(["-hwaccel".to_string(), "vaapi".to_string(), "-hwaccel_output_format".to_string(), "vaapi".to_string()]);
            } else if cfg!(target_os = "linux") && vc_pre.ends_with("_vaapi") && can_hw_decode_source(&input) && !eg.contains("-hwaccel") {
                let va_out = if is_source_10bit(&input) { "p010le" } else { "nv12" };
                args.extend(["-hwaccel".to_string(), "vaapi".to_string(), "-hwaccel_output_format".to_string(), va_out.to_string()]);
            } else if nvenc_zero_copy {
                args.extend(["-hwaccel".to_string(), "cuda".to_string(), "-hwaccel_output_format".to_string(), "cuda".to_string()]);
            } else if vc_pre.ends_with("_nvenc") && can_hw_decode_source(&input) && !eg.contains("-hwaccel") {
                args.extend(["-hwaccel".to_string(), "cuda".to_string()]);
            } else if cfg!(target_os = "linux") && vc_pre.ends_with("_qsv") && !eg.contains("-init_hw_device") {
                args.extend([
                    "-init_hw_device".to_string(), format!("vaapi=va:{}", detect_intel_vaapi_device()),
                    "-init_hw_device".to_string(), "qsv=hw@va".to_string(),
                ]);
                if can_hw_decode_source(&input) && !eg.contains("-hwaccel") {
                    let qsv_out = if is_source_10bit(&input) { "p010le" } else { "nv12" };
                    args.extend(["-hwaccel".to_string(), "qsv".to_string(), "-hwaccel_output_format".to_string(), qsv_out.to_string()]);
                }
            } else if vc_pre.ends_with("_amf") && can_hw_decode_source(&input) && !eg.contains("-hwaccel") {
                if cfg!(target_os = "windows") && !vf_en.text().contains("tonemap=") {
                    args.extend(["-hwaccel".to_string(), "d3d11va".to_string()]);
                }
            } else if is_cpu_enc && has_vulkan_gpu_filter(&vf_pre_text) && !eg.contains("-init_hw_device") {
                let vk_dev = detect_best_vulkan_device();
                args.extend(["-init_hw_device".to_string(), format!("vulkan=vk:{}", vk_dev)]);
            } else if is_cpu_enc && !eg.contains("-hwaccel") {
                args.extend(detect_cpu_assist_hwaccel_args(&input, has_qsv));
            }
            if vf_en.text().contains("smpte2084") && !eg.contains("-mastering_display") {
                args.extend([
                    "-mastering_display".to_string(),
                    "G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1)".to_string(),
                    "-content_light".to_string(),
                    "1000,400".to_string(),
                ]);
            }
            let t_start = ts_en.text().trim().to_string();
            let t_end = te_en.text().trim().to_string();
            if !t_start.is_empty() && !eg.contains("-ss") {
                args.extend(["-ss".to_string(), t_start]);
            }
            if !t_end.is_empty() && !eg.contains("-to") {
                args.extend(["-to".to_string(), t_end]);
            }
            args.push("-i".to_string());
            args.push(input.clone());

            let sp = s_en.text().trim().to_string(); let sm = s_md.selected(); let sd = s_dl.text().trim().to_string();
            if sm == 2 && !sp.is_empty() { if !sd.is_empty() { args.extend(["-itsoffset".into(), sd]); } args.extend(["-i".into(), sp.clone()]); }
            let mut vc = get_dropdown_text(&v_dd, "copy").split_whitespace().next().unwrap_or("copy").to_string();
            let first_active_sub: Option<usize> = tcs_d.borrow().iter().enumerate().find(|(_, c)| c.is_active()).map(|(i, _)| i);
            let burn_internal = sm == 1 && sp.is_empty() && first_active_sub.is_some();
            if vc == "copy" && (!vf_en.text().trim().is_empty() || (sm == 1 && (!sp.is_empty() || burn_internal))) { vc = "libx264".into(); }
            if vc.starts_with("none") {
                args.push("-vn".to_string());
            } else {
                let p_mode = detect_preset_mode(&vc);
                args.extend(["-c:v".to_string(), vc.clone()]);

                let vc_low = vc.to_lowercase();
                let vb_val = vb_en.text().trim().to_string();
                for (flag, entry) in [("-crf", &crf_en), ("-b:v", &vb_en), ("-r", &fps_en)] {
                    let val = entry.text().trim().to_string();
                    if !val.is_empty() {
                        if flag == "-crf" {
                            if vc_low.ends_with("_amf") {
                                if vc_low.contains("av1") {
                                    let q_num = val.parse::<f64>().unwrap_or(24.0);
                                    let av1_qp = if q_num <= 51.0 { (q_num * 5.0).round().clamp(0.0, 255.0) as u32 } else { q_num.round().clamp(0.0, 255.0) as u32 };
                                    let q_str = av1_qp.to_string();
                                    args.extend(["-rc".into(), "cqp".into(), "-qp_i".into(), q_str.clone(), "-qp_p".into(), q_str]);
                                } else {
                                    args.extend(["-rc".into(), "cqp".into(), "-qp_i".into(), val.clone(), "-qp_p".into(), val.clone()]);
                                    if vc_low.contains("264") { args.extend(["-qp_b".into(), val]); }
                                }
                            } else if vc_low.ends_with("_vulkan") {
                                args.extend(["-qp".into(), val]);
                        } else if vc_low.ends_with("_nvenc") {
                                args.extend(["-cq".into(), val]);
                            } else if vc_low == "vp9_vaapi" {
                                args.extend(["-global_quality".into(), val]);
                            } else if vc_low.ends_with("_vaapi") {
                                args.extend(["-rc_mode".into(), "CQP".into(), "-qp".into(), val]);
                            } else if vc_low == "vp9_qsv" {
                                args.extend(["-q:v".into(), val]);
                            } else if vc_low.ends_with("_qsv") {
                                if ch_d.selected() == 2 {
                                    args.extend(["-q:v".into(), val]);
                                } else {
                                    args.extend(["-global_quality".into(), val]);
                                }
                            } else if vc_low.ends_with("_videotoolbox") || vc_low.ends_with("_mf") {
                                args.extend(["-q:v".into(), val]);
                            } else if vc_low.starts_with("libvpx") {
                                args.extend(["-crf".into(), val]);
                                if vb_val.is_empty() { args.extend(["-b:v".into(), "0".into()]); }
                            } else if ["mpeg2video","mpeg4","libxvid","libtheora","wmv1","wmv2","flv","h263","h263p"].contains(&vc_low.as_str()) {
                                args.extend(["-q:v".into(), val.parse::<u32>().unwrap_or(4).clamp(1, 31).to_string()]);
                            } else if vc_low.starts_with("prores") || vc_low == "dnxhd" || vc_low == "ffv1" {
                            } else {
                                args.extend(["-crf".into(), val]);
                            }
                        } else {
                            args.extend([flag.to_string(), val]);
                        }
                    }
                }

                if vc_low.starts_with("prores") {
                    if !ev_en.text().contains("-profile") { args.extend(["-profile:v".into(), "3".into()]); }
                    if !ev_en.text().contains("-pix_fmt") { args.extend(["-pix_fmt".into(), "yuv422p10le".into()]); }
                } else if vc_low == "dnxhd" {
                    if !ev_en.text().contains("-profile") { args.extend(["-profile:v".into(), "dnxhr_hq".into()]); }
                    if !ev_en.text().contains("-pix_fmt") { args.extend(["-pix_fmt".into(), "yuv422p".into()]); }
                } else if vc_low == "ffv1" {
                    if !ev_en.text().contains("-level") { args.extend(["-level".into(), "3".into(), "-g".into(), "1".into()]); }
                }

                let p_raw = get_dropdown_text(&pre_dd, (if is_arabic_system() { "افتراضي" } else { "Default" }));
                if !p_raw.starts_with((if is_arabic_system() { "افتراضي" } else { "Default" })) && !p_raw.starts_with("غير متاح") && !p_raw.starts_with("Default") && !p_raw.starts_with("Not available") {
                    let p_val = p_raw.split_whitespace().next().unwrap_or("").to_string();
                    if !p_val.is_empty() {
                        match p_mode {
                            PresetMode::CpuUsed => args.extend(["-cpu-used".to_string(), p_val]),
                            PresetMode::Rav1eSpeed => args.extend(["-speed".to_string(), p_val]),
                            PresetMode::AmfQuality => args.extend(["-quality".to_string(), p_val]),
                            PresetMode::VulkanUsage => args.extend(["-usage".to_string(), p_val]),
                            PresetMode::VaapiCompression => args.extend(["-compression_level".to_string(), p_val]),
                            PresetMode::None => {}
                            _ => args.extend(["-preset".to_string(), p_val]),
                        }
                    }
                }

                let ev = ev_en.text().to_string();
                let is_hw = is_known_hw_encoder(&vc);
                let want_10bit = want_10bit_pre;
                let vf_text = vf_en.text().to_string();
                let is_hdr10_filter = vf_text.contains("smpte2084") && !vf_text.contains("tonemapping=");
                let is_bt2020_filter = vf_text.contains("bt2020");
                if vf_text.contains("tonemap=") {
                    let tm_yuv = if want_10bit { "format=yuv420p10le" } else { "format=yuv420p" };
                    if let Some(vf_idx) = args.iter().position(|x| x == "-vf") {
                        if let Some(existing_vf) = args.get_mut(vf_idx + 1) {
                            if !existing_vf.contains("yuv420p") {
                                *existing_vf = format!("{},{}", existing_vf, tm_yuv);
                            }
                        }
                    }
                }
                if vf_text.contains("tonemap=") {
                    let tm_yuv = if want_10bit { "format=yuv420p10le" } else { "format=yuv420p" };
                    if let Some(vf_idx) = args.iter().position(|x| x == "-vf") {
                        if let Some(existing_vf) = args.get_mut(vf_idx + 1) {
                            if !existing_vf.contains("yuv420p") {
                                *existing_vf = format!("{},{}", existing_vf, tm_yuv);
                            }
                        }
                    }
                }

                if !vc.starts_with("copy") {
                    if is_hw {
                        let hw_ch = if ch_d.selected() > 0 && test_hw_chroma_works(&vc, ch_d.selected()) { ch_d.selected() } else { 0 };
                        if vc_low == "vp9_qsv" && !ev.contains("-low_power") {
                            args.extend(["-low_power".into(), "1".into()]);
                        }
                        let merge_vf_chain = |args_v: &mut Vec<String>, suffix: Option<&str>| {
                            let mut parts: Vec<String> = Vec::new();
                            let mut i = 0;
                            while i < args_v.len() {
                                if (args_v[i] == "-vf" || args_v[i] == "-filter:v") && i + 1 < args_v.len() {
                                    let val = args_v[i + 1].trim().to_string();
                                    if !val.is_empty() { parts.push(val); }
                                    args_v.drain(i..=i + 1);
                                } else {
                                    i += 1;
                                }
                            }
                            if let Some(sfx) = suffix {
                                parts = parts.into_iter()
                                    .map(|p| p.replace("format=p010le,hwupload", "").replace("format=nv12,hwupload", "").replace("hwupload", "").trim_matches(',').to_string())
                                    .filter(|p| !p.is_empty())
                                    .collect();
                                parts.push(sfx.to_string());
                            }
                            if !parts.is_empty() {
                                args_v.extend(["-vf".into(), parts.join(",")]);
                            }
                        };
                        if vc_low.ends_with("_vulkan") {
                            if !args.iter().any(|a| a == "-init_hw_device") && !ev_en.text().contains("-init_hw_device") {
                                let vk_dev = detect_best_vulkan_device();
                                args.insert(0, format!("vulkan=vk:{}", vk_dev));
                                args.insert(0, "-init_hw_device".into());
                            }
                            if !args.iter().any(|a| a == "-filter_hw_device") {
                                args.extend(["-filter_hw_device".into(), "vk".into()]);
                            }
                            let vk_fmt = if (want_10bit || px_d.selected() == 1 || (px_d.selected() == 3 && is_source_10bit(&input))) && !vc_low.contains("264") { "format=p010le,hwupload" } else { "format=nv12,hwupload" };
                            if has_vulkan_gpu_filter(&vf_text) {
                                if !args.iter().any(|a| a == "-filter_hw_device") {
                                    args.extend(["-filter_hw_device".into(), "vk".into()]);
                                }
                                let out_pf = if px_d.selected() == 1 && !vc_low.contains("264") { "p010le" } else { "nv12" };
                                let mut existing_parts: Vec<String> = Vec::new();
                                let mut idx = 0;
                                while idx < args.len() {
                                    if (args[idx] == "-vf" || args[idx] == "-filter:v") && idx + 1 < args.len() {
                                        let v = args[idx + 1].trim().to_string();
                                        if !v.is_empty() { existing_parts.push(v); }
                                        args.drain(idx..=idx + 1);
                                    } else {
                                        idx += 1;
                                    }
                                }
                                let mut is_placebo = false;
                                for item in existing_parts.iter_mut() {
                                    if item.to_lowercase().contains("libplacebo") {
                                        is_placebo = true;
                                        *item = item.replace(":format=p010le", "").replace(":format=nv12", "");
                                    }
                                }
                                let mut full_chain: Vec<String> = Vec::new();
                                if is_placebo {
                                    let up_fmt = if is_source_10bit(&input) || want_10bit { "format=p010le,hwupload" } else { "format=nv12,hwupload" };
                                    full_chain.push(up_fmt.to_string());
                                    for item in existing_parts.iter_mut() {
                                        if let Some(pos) = item.find("libplacebo=") {
                                            let end = item[pos..].find(',').map(|i| pos + i).unwrap_or(item.len());
                                            item.insert_str(end, &format!(":format={}", out_pf));
                                        }
                                    }
                                    full_chain.extend(existing_parts);
                                } else {
                                    let up_fmt = if is_source_10bit(&input) || want_10bit { "format=p010le,hwupload" } else { "format=nv12,hwupload" };
                                    full_chain.push(up_fmt.to_string());
                                    full_chain.extend(existing_parts);
                                    full_chain.push(format!("hwdownload,format={}", out_pf));
                                }
                            } else if vk_zero_copy {
                                merge_vf_chain(&mut args, None);
                            } else {
                                merge_vf_chain(&mut args, Some(vk_fmt));
                            }
                        } else if vc_low.ends_with("_vaapi") {
                            if !ev_en.text().contains("-profile") && (vc_low.contains("hevc") || vc_low.contains("265")) {
                                if hw_ch > 0 { args.extend(["-profile:v".into(), "rext".into()]); }
                                else if want_10bit { args.extend(["-profile:v".into(), "main10".into()]); }
                            }
                            if !ev_en.text().contains("-async_depth") {
                                args.extend(["-async_depth".into(), "4".into()]);
                            }
                            if vaapi_zero_copy && hw_ch == 0 && !want_10bit {
                                merge_vf_chain(&mut args, None);
                            } else {
                                let vaapi_fmt = if hw_ch == 1 { "format=y210,hwupload" } else if hw_ch == 2 { "format=yuv444p,hwupload" } else if want_10bit { "format=p010le,hwupload" } else if px_d.selected() == 0 { "format=nv12,hwupload" } else { "hwupload" };
                                merge_vf_chain(&mut args, Some(vaapi_fmt));
                            }
                        } else if vc_low.ends_with("_nvenc") {
                            if !ev_en.text().contains("-rc-lookahead") {
                                args.extend(["-rc-lookahead".into(), "32".into()]);
                            }
                        } else {
                            if vc_low.ends_with("_amf") {
                                if !vc_low.contains("av1") && !vc_low.contains("hevc") && !ev_en.text().contains("-preanalysis") {
                                    args.extend(["-preanalysis".into(), "1".into()]);
                                }
                                if !ev_en.text().contains("-pix_fmt") && want_10bit && !vc_low.contains("264") {
                                    args.extend(["-pix_fmt".into(), "p010le".into()]);
                                }
                            }
                            if !vc_low.ends_with("_amf") {
                            if !ev_en.text().contains("-profile") {
                                if vc_low.contains("hevc") || vc_low.contains("265") {
                                    if hw_ch > 0 { args.extend(["-profile:v".into(), "rext".into()]); }
                                    else if want_10bit { args.extend(["-profile:v".into(), "main10".into()]); }
                                } else if vc_low.contains("264") {
                                    if hw_ch == 2 { args.extend(["-profile:v".into(), "high444p".into()]); }
                                    else if want_10bit && !is_known_hw_encoder(&vc_low) { args.extend(["-profile:v".into(), "high10".into()]); }
                                }
                            }
                            if !ev_en.text().contains("-pix_fmt") {
                                if hw_ch == 1 { args.extend(["-pix_fmt".into(), "y210le".into()]); }
                                else if hw_ch == 2 {
                                    let pf_444 = if want_10bit {
                                        if vc_low.ends_with("_qsv") { "yuv444p10le" } else { "yuv444p16le" }
                                    } else {
                                        "yuv444p"
                                    };
                                    args.extend(["-pix_fmt".into(), pf_444.into()]);
                                }
                                else if want_10bit && !(is_known_hw_encoder(&vc_low) && vc_low.contains("264")) { args.extend(["-pix_fmt".into(), "p010le".into()]); }
                            }
                            }
                        }
                    } else {
                        if has_vulkan_gpu_filter(&vf_text) {
                            if !args.iter().any(|a| a == "-filter_hw_device") {
                                args.extend(["-filter_hw_device".into(), "vk".into()]);
                            }
                            let cpu_fmt = if want_10bit { "format=yuv420p10le" } else { "format=yuv420p" };
                            let mut existing_parts: Vec<String> = Vec::new();
                            let mut idx = 0;
                            while idx < args.len() {
                                if (args[idx] == "-vf" || args[idx] == "-filter:v") && idx + 1 < args.len() {
                                    let v = args[idx + 1].trim().to_string();
                                    if !v.is_empty() { existing_parts.push(v); }
                                    args.drain(idx..=idx + 1);
                                } else {
                                    idx += 1;
                                }
                            }
                            if existing_parts.is_empty() && !vf_text.trim().is_empty() {
                                existing_parts.push(vf_text.trim().to_string());
                            }
                            existing_parts.push(cpu_fmt.to_string());
                            args.extend(["-vf".into(), existing_parts.join(",")]);
                        }
                        if !ev_en.text().contains("-pix_fmt") {
                        let ch_sub = if vc_low.contains("svtav1") { "420" } else { match ch_d.selected() { 1 => "422", 2 => "444", _ => "420" } };
                        if vc_low.starts_with("prores") {
                            args.extend(["-pix_fmt".into(), if ch_sub == "444" { "yuva444p10le" } else { "yuv422p10le" }.into()]);
                        } else if ["utvideo","huffyuv","ffvhuff"].contains(&vc_low.as_str()) {
                            args.extend(["-pix_fmt".into(), if ch_sub == "444" { "yuv444p" } else { "yuv422p" }.into()]);
                        } else {
                            let s12 = vc_low.contains("265") || vc_low.contains("aom") || vc_low.contains("vp9") || vc_low == "ffv1";
                            let pf = match px_d.selected() {
                                0 => format!("yuv{}p", ch_sub),
                                1 => format!("yuv{}p10le", ch_sub),
                                2 => if s12 { format!("yuv{}p12le", ch_sub) } else { format!("yuv{}p10le", ch_sub) },
                                3 => if is_source_10bit(&input) { format!("yuv{}p10le", ch_sub) } else { format!("yuv{}p", ch_sub) },
                                _ => format!("yuv{}p", ch_sub),
                            };
                            args.extend(["-pix_fmt".into(), pf]);
                        }
                        }
                    }
                }
                if !ev.contains("-colorspace") && !ev.contains("-color_primaries") {
                    if is_hdr10_filter {
                        args.extend([
                            "-colorspace".into(), "bt2020nc".into(),
                            "-color_primaries".into(), "bt2020".into(),
                            "-color_trc".into(), "smpte2084".into(),
                        ]);
                        if vc.contains("265") && !is_hw && !ev.contains("-x265-params") {
                            args.extend([
                                "-x265-params".into(),
                                "hdr-opt=1:repeat-headers=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400".into(),
                            ]);
                        } else if vc.contains("svtav1") && !ev.contains("-svtav1-params") {
                            args.extend([
                                "-svtav1-params".into(),
                                "enable-hdr=1:color-primaries=9:transfer-characteristics=16:matrix-coefficients=9:mastering-display=G(0.265,0.690)B(0.150,0.060)R(0.680,0.320)WP(0.3127,0.3290)L(1000.0,0.0001):content-light=1000,400".into(),
                            ]);
                        } else if is_hw && !ev.contains("-bsf:v") {
                            if vc.contains("hevc") || vc.contains("265") {
                                args.extend([
                                    "-bsf:v".into(),
                                    "hevc_metadata=colour_primaries=9:transfer_characteristics=16:matrix_coefficients=9".into(),
                                ]);
                            } else if vc.contains("av1") {
                                args.extend([
                                    "-bsf:v".into(),
                                    "av1_metadata=color_primaries=9:transfer_characteristics=16:matrix_coefficients=9".into(),
                                ]);
                            }
                        }
                    } else if is_bt2020_filter {
                        args.extend([
                            "-colorspace".into(), "bt2020nc".into(),
                            "-color_primaries".into(), "bt2020".into(),
                            "-color_trc".into(), "bt2020-10".into(),
                        ]);
                    } else if vf_text.contains("tonemap=") || vf_text.contains("tonemapping=") || vf_text.contains("all=bt709") || (vf_text.contains("p=bt709") && vf_text.contains("t=bt709")) {
                        args.extend([
                            "-colorspace".into(), "bt709".into(),
                            "-color_primaries".into(), "bt709".into(),
                            "-color_trc".into(), "bt709".into(),
                        ]);
                        if !ev.contains("-bsf:v") {
                            if vc.contains("av1") {
                                args.extend([
                                    "-bsf:v".into(),
                                    "av1_metadata=color_primaries=1:transfer_characteristics=1:matrix_coefficients=1".into(),
                                ]);

                            }
                        }
                    } else if is_hw {
                        let ctags = probe_color_tags(&input);
                        let is_sdr_709 = ctags.iter().any(|x| x == "bt709") && !ctags.iter().any(|x| x.contains("2020") || x.contains("smpte2084") || x.contains("arib"));
                        args.extend(ctags);
                        if is_sdr_709 && vc.contains("av1") && !ev.contains("-bsf:v") {
                            args.extend(["-bsf:v".into(), "av1_metadata=color_primaries=1:transfer_characteristics=1:matrix_coefficients=1".into()]);
                        }
                    }
                }
                if !ev.trim().is_empty() {
                    args.extend(parse_shell_args(&ev));
                }
            }

            let ac_full = get_dropdown_text(&a_dd, "copy"); let ac = ac_full.split(" (").next().unwrap_or(&ac_full).trim().to_string();
            if ac.starts_with("none") {
                args.push("-an".to_string());
            } else {
                let is_opus = ac == "opus" || ac == "libopus";
                let is_copy = ac == "copy";
                let final_ac = if ac == "opus" { "libopus".to_string() } else { ac.clone() };
                args.extend(["-c:a".to_string(), final_ac]);
                if !is_copy {
                    let br_val = match ab_dd.selected() {
                        1 => Some("96k".to_string()),
                        2 => Some("128k".to_string()),
                        3 => Some("160k".to_string()),
                        4 => Some("192k".to_string()),
                        5 => Some("256k".to_string()),
                        6 => Some("320k".to_string()),
                        7 => Some("512k".to_string()),
                        8 => Some("640k".to_string()),
                        9 => Some("648k".to_string()),
                        10 => Some("768k".to_string()),
                        11 => {
                            let raw = ab_en.text().trim().to_string();
                            if raw.is_empty() {
                                None
                            } else if raw.chars().all(|c| c.is_ascii_digit()) {
                                Some(format!("{}k", raw))
                            } else {
                                Some(raw)
                            }
                        }
                        _ => None,
                    };
                    if let Some(bv) = br_val {
                        args.extend(["-b:a".to_string(), bv]);
                    }

                    let sr_val = match ar_dd.selected() {
                        1 => Some("32000".to_string()),
                        2 => Some("44100".to_string()),
                        3 => Some("48000".to_string()),
                        4 => Some("96000".to_string()),
                        5 => Some("192000".to_string()),
                        6 => {
                            let raw = ar_en.text().trim().trim_end_matches(|c: char| c.is_ascii_alphabetic() || c.is_whitespace()).to_string();
                            if raw.is_empty() { None } else { Some(raw) }
                        }
                        _ => None,
                    };
                    if let Some(sv) = sr_val {
                        args.extend(["-ar".to_string(), sv]);
                    }

                    match ac_dd.selected() {
                        1 => {
                            args.extend(["-ac".to_string(), "1".to_string()]);
                        }
                        2 => {
                            args.extend(["-ac".to_string(), "2".to_string()]);
                        }
                        3 => {
                            args.extend(["-channel_layout".to_string(), "2.1".to_string()]);
                            if is_opus { args.extend(["-mapping_family".to_string(), "1".to_string()]); }
                        }
                        4 => {
                            args.extend(["-ac".to_string(), "6".to_string()]);
                            if is_opus { args.extend(["-mapping_family".to_string(), "1".to_string()]); }
                        }
                        5 => {
                            args.extend(["-ac".to_string(), "8".to_string()]);
                            if is_opus { args.extend(["-mapping_family".to_string(), "1".to_string()]); }
                        }
                        6 => {
                            let val = ac_en.text().trim().to_string();
                            if !val.is_empty() {
                                args.extend(["-ac".to_string(), val.clone()]);
                                if is_opus {
                                    if let Ok(ch) = val.parse::<u32>() {
                                        if ch > 2 {
                                            args.extend(["-mapping_family".to_string(), "1".to_string()]);
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }

            let mut vfs = Vec::new();
            if !vf_en.text().trim().is_empty() && !(is_cpu_enc && has_vulkan_gpu_filter(&vf_en.text())) { vfs.push(vf_en.text().trim().to_string()); }
            if sm == 1 && (!sp.is_empty() || burn_internal) {
                let mut st = Vec::new();
                let f_fam = s_fnt.borrow().trim().to_string();
                if !f_fam.is_empty() { st.push(format!("FontName={}", f_fam.replace(',', " "))); }
                if s_bld.is_active() { st.push("Bold=1".into()); }
                if s_itl.is_active() { st.push("Italic=1".into()); }
                if s_sz.selected() > 0 { st.push(format!("FontSize={}", ["","16","20","24","28","34"][s_sz.selected() as usize])); }
                if s_cl.selected() > 0 { st.push(format!("PrimaryColour={}", ["","&H00FFFFFF","&H0000FFFF","&H00FFFF00","&H0000FF00"][s_cl.selected() as usize])); }
                match s_out.selected() {
                    1 => st.push("BorderStyle=1,Outline=0".into()),
                    2 => st.push("BorderStyle=1,Outline=1".into()),
                    3 => st.push("BorderStyle=1,Outline=2".into()),
                    4 => st.push("BorderStyle=1,Outline=3".into()),
                    5 => st.push("BorderStyle=1,Outline=4".into()),
                    6 => st.push("BorderStyle=3,BackColour=&H80000000".into()),
                    _ => {}
                }
                match s_shd.selected() {
                    1 => st.push("Shadow=0".into()),
                    2 => st.push("Shadow=1".into()),
                    3 => st.push("Shadow=2".into()),
                    4 => st.push("Shadow=3".into()),
                    5 => st.push("Shadow=4".into()),
                    _ => {}
                }
                let sub_src = if !sp.is_empty() {
                    format!("subtitles='{}'", escape_sub(&sp))
                } else {
                    format!("subtitles='{}':si={}", escape_sub(&input), first_active_sub.unwrap_or(0))
                };
                vfs.push(if st.is_empty() { sub_src } else { format!("{}:force_style='{}'", sub_src, st.join(",")) });
            }
            let mut merged_vfs: Vec<String> = Vec::new();
            let mut idx_f = 0;
            while idx_f < args.len() {
                if (args[idx_f] == "-vf" || args[idx_f] == "-filter:v") && idx_f + 1 < args.len() {
                    let v = args[idx_f + 1].trim().to_string();
                    if !v.is_empty() { merged_vfs.push(v); }
                    args.drain(idx_f..=idx_f + 1);
                } else {
                    idx_f += 1;
                }
            }
            merged_vfs.extend(vfs);
            if vc.ends_with("_vulkan") {
        if !args.iter().any(|x| x == "-init_hw_device") {
            let vk_dev = detect_best_vulkan_device();
            args.insert(0, format!("vulkan=vk:{}", vk_dev));
            args.insert(0, "-init_hw_device".into());
        }
        if !args.iter().any(|x| x == "-filter_hw_device") {
            args.extend(["-filter_hw_device".into(), "vk".into()]);
        }
        merged_vfs = merged_vfs.into_iter()
            .map(|p| p
                .replace("format=p010|vulkan,hwupload", "")
                .replace("format=nv12|vulkan,hwupload", "")
                .replace("format=nv12|p010|vulkan,hwupload", "")
                .replace("format=p010le,hwupload", "")
                .replace("format=nv12,hwupload", "")
                .replace("hwupload", "")
                .trim_matches(',')
                .to_string())
            .filter(|p| !p.is_empty())
            .collect();

        let is_10 = px_d.selected() == 1 || (px_d.selected() == 3 && is_source_10bit(&input));
        let out_fmt = if px_d.selected() == 1 && !vc.to_lowercase().contains("264") { "p010le" } else { "nv12" };
        let vk_up = if is_source_10bit(&input) || is_10 { "format=p010le,hwupload" } else { "format=nv12,hwupload" };

        let joined_check = {
                let mut _vf = merged_vfs.join(",");
                if vc.ends_with("_vulkan") && _vf.to_lowercase().contains("libplacebo") && !_vf.ends_with("hwupload") {
                    let _is10 = px_d.selected() == 1 || (px_d.selected() == 3 && is_source_10bit(&input));
                    let _fmt = if _is10 { "p010le" } else { "nv12" };
                    _vf = format!("{},format={},hwupload", _vf, _fmt);
                }
                _vf
            };
        if has_vulkan_gpu_filter(&joined_check) {
            let mut has_placebo_flt = false;
            merged_vfs.retain(|x| !x.starts_with("hwdownload"));
            for item in merged_vfs.iter_mut() {
                if item.to_lowercase().contains("libplacebo") {
                    has_placebo_flt = true;
                    *item = item.replace(":format=p010le", "").replace(":format=nv12", "");
                }
            }
            if has_placebo_flt {
                merged_vfs.push(format!("format={},hwupload", out_fmt));
            } else {
                merged_vfs.insert(0, vk_up.to_string());
                if joined_check.to_lowercase().contains("libplacebo") {
                    merged_vfs.push(format!("format={},hwupload", out_fmt));
                }
            }
        } else if !merged_vfs.is_empty() || !vk_zero_copy {
            merged_vfs.push(format!("format={},hwupload", out_fmt));
        }
    } else if cfg!(target_os = "linux") && vc.ends_with("_vaapi") && !vaapi_zero_copy && !merged_vfs.iter().any(|p| p.contains("hwupload")) {
                let va_fmt = if px_d.selected() == 1 || (px_d.selected() == 3 && is_source_10bit(&input)) { "format=p010le,hwupload" } else if px_d.selected() == 0 { "format=nv12,hwupload" } else { "hwupload" };
                merged_vfs.push(va_fmt.to_string());
            }
            if !merged_vfs.is_empty() {
                let mut final_vf = merged_vfs.join(",");
                if vc.ends_with("_vulkan") && final_vf.to_lowercase().contains("libplacebo") && !final_vf.ends_with("hwupload") {
                    let is_10 = px_d.selected() == 1 || (px_d.selected() == 3 && is_source_10bit(&input));
                    let out_fmt = if is_10 && !vc.to_lowercase().contains("264") { "p010le" } else { "nv12" };
                    final_vf = format!("{},format={},hwupload", final_vf, out_fmt);
                }
                args.extend(["-vf".into(), final_vf]);
            }
            let mut afs: Vec<String> = Vec::new();
            if !ac.starts_with("none") && ac != "copy" {
                let vol_filter = match vol_dd.selected() {
                    1 => Some("volume=-6dB".to_string()),
                    2 => Some("volume=-3dB".to_string()),
                    3 => Some("volume=3dB".to_string()),
                    4 => Some("volume=6dB".to_string()),
                    5 => Some("volume=10dB".to_string()),
                    6 => Some("volume=12dB".to_string()),
                    7 => {
                        let raw = vol_en.text().trim().to_string();
                        if raw.is_empty() {
                            None
                        } else if raw.to_lowercase().ends_with("db") {
                            Some(format!("volume={}", raw))
                        } else {
                            Some(format!("volume={}dB", raw))
                        }
                    }
                    _ => None,
                };
                if let Some(vf) = vol_filter {
                    afs.push(vf);
                }
                if ln_chk.is_active() {
                    afs.push("loudnorm".to_string());
                }
            }
            if !af_en.text().trim().is_empty() {
                afs.push(af_en.text().trim().to_string());
            }
            if !afs.is_empty() {
                args.extend(["-af".into(), afs.join(",")]);
            }
            let ext_c = get_dropdown_text(&fmt_dd, "mp4").to_lowercase(); let is_mp4 = ext_c == "mp4" || ext_c == "mov";
            if !["mp3","m4a","flac","wav","opus","ogg"].contains(&ext_c.as_str()) {
                let cbs = tcs_d.borrow();
                let active_idxs: Vec<usize> = cbs.iter().enumerate().filter(|(_, c)| c.is_active()).map(|(i, _)| i).collect();
                let custom_audio = asc_d.is_active();
                let a_idxs: Vec<usize> = if custom_audio {
                    atcs_d.borrow().iter().enumerate().filter(|(_, c)| c.is_active()).map(|(i, _)| i).collect()
                } else {
                    vec![]
                };
                if custom_audio || (!cbs.is_empty() && !active_idxs.is_empty() && !burn_internal) || (sm == 2 && !sp.is_empty()) {
                    args.extend(["-map".into(), "0:v:0".into()]);
                    if !ac.starts_with("none") {
                        if custom_audio {
                            for idx in &a_idxs {
                                args.extend(["-map".into(), format!("0:a:{}", idx)]);
                            }
                        } else {
                            args.extend(["-map".into(), "0:a?".into()]);
                        }
                    }
                    if !burn_internal && !cbs.is_empty() && !active_idxs.is_empty() {
                        for idx in &active_idxs {
                            args.extend(["-map".into(), format!("0:s:{}", idx)]);
                        }
                    }
                    if sm == 2 && !sp.is_empty() { args.extend(["-map".into(), "1:0".into()]); }
                    if ext_c == "mkv" { args.extend(["-map".into(), "0:t?".into()]); }
                    if (!burn_internal && !active_idxs.is_empty()) || (sm == 2 && !sp.is_empty()) {
                        let in_low = input.to_lowercase();
                        let src_has_mov_text = in_low.ends_with(".mp4") || in_low.ends_with(".m4v") || in_low.ends_with(".mov");
                        let sub_codec = if is_mp4 { "mov_text" } else if ext_c == "mkv" && src_has_mov_text { "srt" } else { "copy" };
                        args.extend(["-c:s".into(), sub_codec.into()]);
                    }
                }
                let lg = s_lg.text().trim().to_string(); if sm == 2 && !sp.is_empty() && !lg.is_empty() { args.extend(["-metadata:s:s:0".into(), format!("language={}", lg)]); }
            }

            if vc != "copy" && !vc.starts_with("none") {
                let ram_gb = detect_system_ram_gb();
                let (t_qsize, m_qsize) = if ram_gb >= 16 { ("1024", "2048") } else if ram_gb >= 8 { ("512", "1024") } else { ("256", "512") };
                if !ev_en.text().contains("-thread_queue_size") {
                    args.extend(["-thread_queue_size".to_string(), t_qsize.to_string()]);
                }
                if !ev_en.text().contains("-max_muxing_queue_size") {
                    args.extend(["-max_muxing_queue_size".to_string(), m_qsize.to_string()]);
                }
            }
            let ext = get_dropdown_text(&fmt_dd, "mp4");
            let custom = out_en.text().trim().to_string();
            let out_path = if custom.is_empty() {
                build_default_output_path(&input, &ext)
            } else if std::path::Path::new(&custom).is_dir() {
                let def_full = build_default_output_path(&input, &ext);
                let fname = std::path::Path::new(&def_full)
                    .file_name()
                    .unwrap_or_else(|| std::ffi::OsStr::new("output"));
                std::path::Path::new(&custom).join(fname).to_string_lossy().to_string()
            } else {
                custom
            };
            args.push(out_path);
            Some(args)
        }
    };

    // --- Live Command Preview Auto-Update ---
    let build_img_args = {
        let if_c = img_file.clone(); let fmt_c = img_fmt_dd.clone(); let q_c = img_q_scale.clone();
        let sz_c = img_size_dd.clone(); let w_c = img_w_entry.clone(); let h_c = img_h_entry.clone();
        let rot_c = img_rot_dd.clone(); let fx_c = img_fx_dd.clone();
        Rc::new(move |override_in: Option<&str>, out_dir: Option<&std::path::Path>| -> Option<Vec<String>> {
            let in_p = if let Some(p) = override_in { p.to_string() } else { if_c.borrow().clone()? };
            let f_idx = fmt_c.selected();
            let ext = match f_idx { 0 => "webp", 1 | 2 => "avif", 3 => "hdr", 4 => "exr", 5 => "jpg", 6 => "png", 7 => "bmp", 8 => "tiff", _ => "ico" };
            let src_path = std::path::Path::new(&in_p);
            let stem = src_path.file_stem().and_then(|x| x.to_str()).unwrap_or("image");
            let base_dir = out_dir.unwrap_or_else(|| src_path.parent().unwrap_or_else(|| std::path::Path::new(".")));
            let out_p = { let mut p = base_dir.join(format!("{}.{}", stem, ext)); let mut n = 1; while p.exists() { p = base_dir.join(format!("{}({}).{}", stem, n, ext)); n += 1; } p.to_string_lossy().to_string() };
            let mut vfs: Vec<String> = Vec::new();
            match sz_c.selected() {
                1 => vfs.push("scale=3840:-2".into()), 2 => vfs.push("scale=1920:-2".into()), 3 => vfs.push("scale=1280:-2".into()),
                4 => vfs.push("scale=iw/2:ih/2".into()), 5 => vfs.push("scale=iw/4:ih/4".into()),
                6 => {
                    let wt = w_c.text().trim().to_string(); let ht = h_c.text().trim().to_string();
                    vfs.push(format!("scale={}:{}", if wt.is_empty() { "-2" } else { &wt }, if ht.is_empty() { "-2" } else { &ht }));
                }
                _ => {}
            }
            if f_idx == 9 { vfs.push("scale=256:256:force_original_aspect_ratio=decrease".into()); }
            match rot_c.selected() { 1 => vfs.push("transpose=1".into()), 2 => vfs.push("transpose=2".into()), 3 => vfs.push("hflip,vflip".into()), 4 => vfs.push("hflip".into()), 5 => vfs.push("vflip".into()), _ => {} }
            match fx_c.selected() { 1 => vfs.push("unsharp=5:5:1.0:5:5:0.0".into()), 2 => vfs.push("eq=contrast=1.15:brightness=0.03:saturation=1.1".into()), 3 => vfs.push("hue=s=0".into()), 4 => vfs.push("colorbalance=rs=0.06:gs=0.02:bs=-0.06".into()), _ => {} }
            let mut args = vec!["-y".into(), "-hide_banner".into(), "-i".into(), in_p];
            if vfs.is_empty() && matches!(f_idx, 0 | 1 | 2) { vfs.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into()); }
            if !vfs.is_empty() { args.push("-vf".into()); args.push(vfs.join(",")); }
            let q = q_c.value() as i32;
            match f_idx {
                0 => { args.extend(["-c:v".into(), "libwebp".into(), "-quality".into(), q.to_string()]); }
                1 => { args.extend(["-c:v".into(), "libsvtav1".into(), "-crf".into(), (63 - (q * 50 / 100)).clamp(10, 63).to_string(), "-frames:v".into(), "1".into()]); }
                2 => { args.extend(["-c:v".into(), "libsvtav1".into(), "-pix_fmt".into(), "yuv420p10le".into(), "-color_primaries".into(), "bt2020".into(), "-color_trc".into(), "smpte2084".into(), "-colorspace".into(), "bt2020nc".into(), "-crf".into(), (63 - (q * 50 / 100)).clamp(10, 63).to_string(), "-frames:v".into(), "1".into()]); }
                3 => { args.extend(["-c:v".into(), "hdr".into(), "-frames:v".into(), "1".into()]); }
                4 => { args.extend(["-c:v".into(), "exr".into(), "-frames:v".into(), "1".into()]); }
                5 => { args.extend(["-q:v".into(), ((100 - q) * 30 / 100 + 1).clamp(1, 31).to_string()]); }
                6 => { args.extend(["-compression_level".into(), "6".into()]); }
                9 => { args.extend(["-frames:v".into(), "1".into()]); }
                _ => {}
            }
            args.push(out_p);
            Some(args)
        })
    };
    let refresh_preview = {
        let ba = build_args.clone(); let bia = build_img_args.clone(); let vs_c = view_stack.clone(); let ce = cmd_entry.clone(); let ibd_rp = img_batch_dir.clone();
        move || {
            if vs_c.visible_child_name().as_deref() == Some("images") {
                if let Some(dir) = ibd_rp.borrow().clone() {
                    if let Some(p) = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.extension().and_then(|x| x.to_str()).map(|ext| ["png","jpg","jpeg","webp","avif","bmp","tiff","tif"].contains(&ext.to_lowercase().as_str())).unwrap_or(false)) {
                        if let Some(a) = bia(Some(&p.to_string_lossy()), Some(&dir.join("FFmpegStudio_Converted"))) { ce.set_text(&format_cmd_preview(&a)); }
                    }
                } else if let Some(a) = bia(None, None) { ce.set_text(&format_cmd_preview(&a)); }
            } else if let Some(a) = ba() { ce.set_text(&format_cmd_preview(&a)); }
        }
    };

    {
        let rp = refresh_preview.clone(); view_stack.connect_visible_child_name_notify(move |_| rp());
        let rp1 = refresh_preview.clone(); img_fmt_dd.connect_selected_notify(move |_| rp1());
        let rp2 = refresh_preview.clone(); let wh_r = img_wh_row.clone();
        img_size_dd.connect_selected_notify(move |dd| { wh_r.set_visible(dd.selected() == 6); rp2(); });
        let rp3 = refresh_preview.clone(); img_rot_dd.connect_selected_notify(move |_| rp3());
        let rp4 = refresh_preview.clone(); img_fx_dd.connect_selected_notify(move |_| rp4());
        let rp5 = refresh_preview.clone(); img_q_scale.connect_value_changed(move |_| rp5());
        let rp6 = refresh_preview.clone(); img_w_entry.connect_changed(move |_| rp6());
        let rp7 = refresh_preview.clone(); img_h_entry.connect_changed(move |_| rp7());
        let win_i = window.clone(); let if_s = img_file.clone(); let pic_i = img_pic.clone(); let strip_i = img_strip_box.clone(); let ibd_i = img_batch_dir.clone(); let info_i = img_info_lbl.clone(); let rp_i = refresh_preview.clone();
        img_sel_btn.connect_clicked(move |_| {
            let dlg = gtk::FileDialog::builder().title(if is_ar { "اختر صورة" } else { "Select Image" }).build();
            let filter = gtk::FileFilter::new();
            for ext in ["png","jpg","jpeg","webp","avif","bmp","tiff","tif","gif","heic","PNG","JPG","JPEG","WEBP","AVIF"] { filter.add_suffix(ext); }
            let filters = gio::ListStore::new::<gtk::FileFilter>(); filters.append(&filter); dlg.set_filters(Some(&filters));
            let if_c = if_s.clone(); let pic_c = pic_i.clone(); let strip_c = strip_i.clone(); let ibd_c = ibd_i.clone(); let info_c = info_i.clone(); let rp_c = rp_i.clone();
            dlg.open(Some(&win_i), gio::Cancellable::NONE, move |res| {
                if let Ok(Some(p)) = res.map(|f| f.path()) {
                    *ibd_c.borrow_mut() = None; strip_c.set_visible(false); pic_c.set_visible(true);
                    let p_str = p.to_string_lossy().to_string(); *if_c.borrow_mut() = Some(p_str.clone()); pic_c.set_filename(Some(&p));
                    let sz_kb = std::fs::metadata(&p).map(|m| m.len() / 1024).unwrap_or(0);
                    let probe = new_std_cmd("ffprobe").args(["-v","error","-select_streams","v:0","-show_entries","stream=width,height,codec_name","-of","csv=p=0",&p_str]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                    info_c.set_text(&format!("🖼️ {}
📐 {}  |  💾 {} KB", p.file_name().and_then(|n| n.to_str()).unwrap_or(""), if probe.is_empty() { "Image".into() } else { probe }, sz_kb));
                    rp_c();
                }
            });
        });
    {
        let (win_a, sel_fa, pb_va, st_va, sel_chk_a, trk_chks_a) = (
            window.clone(), selected_file.clone(),
            progress_bar.clone(), status_label.clone(),
            audio_select_chk.clone(), audio_track_checks.clone()
        );
        audio_extract_btn.connect_clicked(move |_| {
            let Some(inp) = sel_fa.borrow().clone() else {
                st_va.set_text(if is_ar { "⚠️ اختر ملف فيديو أولاً من تبويب الملف والصيغة." } else { "⚠️ Please select a video file first." });
                return;
            };
            let dlg = gtk::Window::builder()
                .transient_for(&win_a)
                .modal(true)
                .title(if is_ar { "استخراج الصوت من الفيديو" } else { "Extract Audio from Video" })
                .default_width(420)
                .build();
            let vbox = Box::builder().orientation(Orientation::Vertical).spacing(12).margin_top(16).margin_bottom(16).margin_start(16).margin_end(16).build();
            vbox.append(&Label::builder().label(if is_ar { "اختر صيغة الصوت المستخرج:" } else { "Select output audio format:" }).xalign(0.0).build());
            let fmt_dd = DropDown::from_strings(if is_ar {
                &[
                    "الأصلي دون فقدان جودة (Copy / MKA)",
                    "MP3 عالي الجودة (320kbps)",
                    "AAC متوافق (256kbps)",
                    "FLAC غير مضغوط (بدون فقدان جودة)",
                    "WAV غير مضغوط (PCM)",
                ]
            } else {
                &[
                    "Original Lossless (Copy / MKA)",
                    "MP3 High Quality (320kbps)",
                    "AAC Compatible (256kbps)",
                    "FLAC Lossless",
                    "WAV Uncompressed (PCM)",
                ]
            });
            vbox.append(&fmt_dd);
            let btn_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).halign(gtk::Align::End).build();
            let cancel_btn = Button::with_label(if is_ar { "إلغاء" } else { "Cancel" });
            let go_btn = Button::with_label(if is_ar { "استخراج الآن" } else { "Extract Now" });
            go_btn.add_css_class("suggested-action");
            btn_row.append(&cancel_btn);
            btn_row.append(&go_btn);
            vbox.append(&btn_row);
            dlg.set_child(Some(&vbox));

            let dlg_c = dlg.clone();
            cancel_btn.connect_clicked(move |_| dlg_c.close());

            let (dlg_g, pb_u, st_u, sel_chk_g, trk_chks_g) = (dlg.clone(), pb_va.clone(), st_va.clone(), sel_chk_a.clone(), trk_chks_a.clone());
            go_btn.connect_clicked(move |_| {
                let p = Path::new(&inp);
                let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("audio");
                let parent = p.parent().unwrap_or_else(|| Path::new("."));
                let (ext, enc_args): (&str, Vec<&str>) = match fmt_dd.selected() {
                    1 => ("mp3", vec!["-c:a", "libmp3lame", "-b:a", "320k"]),
                    2 => ("m4a", vec!["-c:a", "aac", "-b:a", "256k"]),
                    3 => ("flac", vec!["-c:a", "flac"]),
                    4 => ("wav", vec!["-c:a", "pcm_s16le"]),
                    _ => ("mka", vec!["-c:a", "copy"]),
                };
                let out_file = parent.join(format!("{}_audio.{}", stem, ext));
                let out_str = out_file.to_string_lossy().to_string();

                let mut fargs: Vec<String> = vec!["-y".into(), "-i".into(), inp.clone(), "-vn".into()];
                let mut mapped = false;
                if sel_chk_g.is_active() {
                    let chks = trk_chks_g.borrow();
                    for (idx, cb) in chks.iter().enumerate() {
                        if cb.is_active() {
                            fargs.extend(["-map".into(), format!("0:a:{}", idx)]);
                            mapped = true;
                            break;
                        }
                    }
                }
                if !mapped {
                    fargs.extend(["-map".into(), "0:a:0".into()]);
                }
                for a in enc_args { fargs.push(a.into()); }
                fargs.push(out_str.clone());

                dlg_g.close();
                st_u.set_text(if is_ar { "⏳ جاري استخراج الصوت من الفيديو..." } else { "⏳ Extracting audio from video..." });
                pb_u.set_fraction(0.25);

                let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
                let out_bg = out_str.clone();
                std::thread::spawn(move || {
                    let run_res = new_std_cmd("ffmpeg").args(&fargs).output();
                    match run_res {
                        Ok(o) if o.status.success() => { let _ = tx.send(Ok(out_bg)); }
                        Ok(o) => {
                            let err = String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("FFmpeg error").to_string();
                            let _ = tx.send(Err(err));
                        }
                        Err(e) => { let _ = tx.send(Err(e.to_string())); }
                    }
                });

                let (pb_t, st_t) = (pb_u.clone(), st_u.clone());
                glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                    match rx.try_recv() {
                        Ok(Ok(saved)) => {
                            pb_t.set_fraction(1.0);
                            let fname = Path::new(&saved).file_name().and_then(|n| n.to_str()).unwrap_or(&saved);
                            st_t.set_text(&if is_ar {
                                format!("✅ تم استخراج الصوت بنجاح: {}", fname)
                            } else {
                                format!("✅ Audio extracted successfully: {}", fname)
                            });
                            glib::ControlFlow::Break
                        }
                        Ok(Err(e)) => { pb_t.set_fraction(0.0); st_t.set_text(&format!("[X] {}", e)); glib::ControlFlow::Break }
                        Err(std::sync::mpsc::TryRecvError::Empty) => { pb_t.pulse(); glib::ControlFlow::Continue }
                        Err(_) => glib::ControlFlow::Break,
                    }
                });
            });
            dlg.present();
        });
    }
    {
        let (sel_f, md_d, val_e, fmt_d, res_d, pb_v, st_v) = (
            selected_file.clone(), vf_mode_dd.clone(), vf_val_en.clone(),
            vf_fmt_dd.clone(), vf_res_dd.clone(), progress_bar.clone(), status_label.clone()
        );
        vf_extract_btn.connect_clicked(move |_| {
            let Some(inp) = sel_f.borrow().clone() else {
                st_v.set_text(if is_ar { "⚠️ اختر ملف فيديو أولاً من تبويب الملف والصيغة." } else { "⚠️ Please select a video file first." });
                return;
            };
            let p = Path::new(&inp);
            let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("video");
            let out_dir = p.parent().unwrap_or_else(|| Path::new(".")).join(format!("{}_Frames", stem));
            let _ = std::fs::create_dir_all(&out_dir);

            let ext = match fmt_d.selected() { 1 => "png", 2 => "webp", 3 => "avif", _ => "jpg" };
            let scale_flt = match res_d.selected() {
                0 => Some("scale=-2:'min(1080,ih)':flags=bilinear"),
                1 => Some("scale=-2:'min(720,ih)':flags=bilinear"),
                _ => None,
            };
            let mode = md_d.selected();
            let raw_val = val_e.text().trim().to_string();
            let mut fargs: Vec<String> = vec!["-y".into(), "-hwaccel".into(), "auto".into(), "-threads".into(), "3".into()];
            let out_pattern = if mode == 0 {
                let ts = if raw_val.is_empty() { "00:00:05".to_string() } else { raw_val };
                fargs.extend(["-ss".into(), ts.clone(), "-i".into(), inp.clone(), "-frames:v".into(), "1".into()]);
                if let Some(sc) = scale_flt { fargs.extend(["-vf".into(), sc.into()]); }
                out_dir.join(format!("frame_{}.{}", ts.replace(':', "-"), ext)).to_string_lossy().to_string()
            } else if mode == 1 {
                let sec: f64 = raw_val.parse::<f64>().unwrap_or(5.0).max(0.1);
                let vf_s = match scale_flt { Some(sc) => format!("fps=1/{},{}", sec, sc), None => format!("fps=1/{}", sec) };
                fargs.extend(["-i".into(), inp.clone(), "-vf".into(), vf_s]);
                out_dir.join(format!("frame_%04d.{}", ext)).to_string_lossy().to_string()
            } else if mode == 2 {
                let thr: f64 = raw_val.parse::<f64>().unwrap_or(0.35).clamp(0.05, 0.95);
                let vf_s = match scale_flt { Some(sc) => format!("select='gt(scene,{})',{}", thr, sc), None => format!("select='gt(scene,{})'", thr) };
                fargs.extend(["-i".into(), inp.clone(), "-vf".into(), vf_s, "-fps_mode".into(), "vfr".into()]);
                out_dir.join(format!("scene_%04d.{}", ext)).to_string_lossy().to_string()
            } else {
                fargs.extend(["-i".into(), inp.clone()]);
                if let Some(sc) = scale_flt { fargs.extend(["-vf".into(), sc.into()]); }
                fargs.extend(["-fps_mode".into(), "passthrough".into()]);
                out_dir.join(format!("frame_%06d.{}", ext)).to_string_lossy().to_string()
            };
            if ext == "jpg" { fargs.extend(["-q:v".into(), "2".into()]); }
            else if ext == "png" { fargs.extend(["-compression_level".into(), "3".into()]); }
            else if ext == "webp" { fargs.extend(["-quality".into(), "90".into()]); }
            else if ext == "avif" { fargs.extend(["-crf".into(), "22".into(), "-pix_fmt".into(), "yuv420p".into()]); }
            fargs.push(out_pattern);

            st_v.set_text(if is_ar { "⏳ جاري استخراج صور الفيديو..." } else { "⏳ Extracting video frames..." });
            pb_v.set_fraction(0.25);

            let (tx, rx) = std::sync::mpsc::channel::<Result<usize, String>>();
            let out_dir_bg = out_dir.clone();
            std::thread::spawn(move || {
                let run_res = if cfg!(target_os = "linux") && std::path::Path::new("/usr/bin/nice").exists() {
                    std::process::Command::new("/usr/bin/nice").args(["-n", "15", "ffmpeg"]).args(&fargs).output()
                } else {
                    new_std_cmd("ffmpeg").args(&fargs).output()
                };
                match run_res {
                    Ok(o) if o.status.success() => {
                        let cnt = std::fs::read_dir(&out_dir_bg).map(|r| r.flatten().count()).unwrap_or(1);
                        let _ = tx.send(Ok(cnt));
                    }
                    Ok(o) => {
                        let err = String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("FFmpeg error").to_string();
                        let _ = tx.send(Err(err));
                    }
                    Err(e) => { let _ = tx.send(Err(e.to_string())); }
                }
            });

            let (pb_u, st_u, sel_u, out_dir_u) = (pb_v.clone(), st_v.clone(), sel_f.clone(), out_dir.clone());
            glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                match rx.try_recv() {
                    Ok(Ok(cnt)) => {
                        if cfg!(target_os = "linux") {
                            let od_th = out_dir_u.clone();
                            std::thread::spawn(move || {
                                if let Some(cache_home) = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")).or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)) {
                                    let dir_lg = cache_home.join("thumbnails").join("large");
                                    let dir_nm = cache_home.join("thumbnails").join("normal");
                                    let _ = std::fs::create_dir_all(&dir_lg);
                                    let _ = std::fs::create_dir_all(&dir_nm);
                                    if let Ok(entries) = std::fs::read_dir(&od_th) {
                                        for entry in entries.flatten() {
                                            let fp = entry.path();
                                            let Ok(uri) = glib::filename_to_uri(&fp, None) else { continue; };
                                            let Some(md5) = glib::compute_checksum_for_string(glib::ChecksumType::Md5, &uri) else { continue; };
                                            let mtime = std::fs::metadata(&fp).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs().to_string()).unwrap_or_default();
                                            let attrs = [("tEXt::Thumb::URI", uri.as_str()), ("tEXt::Thumb::MTime", mtime.as_str())];
                                            if let Ok(pb_lg) = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&fp, 256, 256, true) {
                                                let _ = pb_lg.savev(&dir_lg.join(format!("{}.png", md5)), "png", &attrs);
                                            }
                                            if let Ok(pb_nm) = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&fp, 128, 128, true) {
                                                let _ = pb_nm.savev(&dir_nm.join(format!("{}.png", md5)), "png", &attrs);
                                            }
                                            std::thread::sleep(std::time::Duration::from_millis(2));
                                        }
                                    }
                                }
                            });
                        }
                        pb_u.set_fraction(1.0);
                        st_u.set_text(&if is_ar {
                            format!("✅ تم استخراج {} صورة داخل مجلد: {}", cnt, out_dir_u.file_name().and_then(|n| n.to_str()).unwrap_or(""))
                        } else {
                            format!("✅ Extracted {} frame(s) into: {}", cnt, out_dir_u.file_name().and_then(|n| n.to_str()).unwrap_or(""))
                        });
                        if let Ok(mut sf) = sel_u.try_borrow_mut() { *sf = Some(out_dir_u.join("index.png").to_string_lossy().to_string()); }
                        glib::ControlFlow::Break
                    }
                    Ok(Err(e)) => { pb_u.set_fraction(0.0); st_u.set_text(&format!("[X] {}", e)); glib::ControlFlow::Break }
                    Err(std::sync::mpsc::TryRecvError::Empty) => { pb_u.pulse(); glib::ControlFlow::Continue }
                    Err(_) => glib::ControlFlow::Break,
                }
            });
        });
    }
    {
        let (vd, fd, ad, crf_e, vf_e, rp_d) = (
            video_dropdown.clone(), format_dropdown.clone(), audio_dropdown.clone(),
            crf_entry.clone(), vf_chain_entry.clone(), refresh_preview.clone()
        );
        let select_dd_matching = |dd: &DropDown, needles: &[&str]| {
            if let Some(model) = dd.model() {
                for needle in needles {
                    for i in 0..model.n_items() {
                        if let Some(obj) = model.item(i) {
                            if let Ok(so) = obj.downcast::<gtk::StringObject>() {
                                let txt = so.string().to_lowercase();
                                if txt.contains(needle) {
                                    dd.set_selected(i);
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        };
        decomp_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected();
            if idx == 0 { return; }
            match idx {
                1 => { select_dd_matching(&vd, &["ffv1"]); select_dd_matching(&fd, &["mkv"]); select_dd_matching(&ad, &["copy"]); crf_e.set_text(""); }
                2 => { select_dd_matching(&vd, &["utvideo"]); select_dd_matching(&fd, &["mkv"]); select_dd_matching(&ad, &["copy"]); crf_e.set_text(""); }
                3 => { select_dd_matching(&vd, &["prores_ks", "prores"]); select_dd_matching(&fd, &["mov"]); select_dd_matching(&ad, &["copy"]); crf_e.set_text(""); }
                4 => { select_dd_matching(&vd, &["dnxhd"]); select_dd_matching(&fd, &["mov"]); select_dd_matching(&ad, &["copy"]); crf_e.set_text(""); }
                5 => { select_dd_matching(&vd, &["hevc_qsv", "hevc_nvenc", "hevc_vaapi", "hevc_amf", "libx265"]); select_dd_matching(&fd, &["mkv"]); select_dd_matching(&ad, &["copy"]); crf_e.set_text("22"); }
                6 => { select_dd_matching(&vd, &["av1_qsv", "av1_nvenc", "av1_vaapi", "av1_amf", "libsvtav1"]); select_dd_matching(&fd, &["mkv"]); select_dd_matching(&ad, &["copy"]); crf_e.set_text("26"); }
                7 => { select_dd_matching(&vd, &["hevc_qsv", "hevc_nvenc", "hevc_vaapi", "hevc_amf", "libx265"]); select_dd_matching(&fd, &["mkv"]); select_dd_matching(&ad, &["aac"]); crf_e.set_text("28"); }
                8 => {
                    select_dd_matching(&vd, &["h264_qsv", "h264_nvenc", "h264_vaapi", "h264_amf", "libx264"]);
                    select_dd_matching(&fd, &["mp4"]);
                    select_dd_matching(&ad, &["aac"]);
                    crf_e.set_text("30");
                    if vf_e.text().trim().is_empty() { vf_e.set_text("scale=-2:'min(1080,ih)':flags=lanczos"); }
                }
                _ => {}
            }
            rp_d();
        });
    }
        let win_b = window.clone(); let st_b = status_label.clone(); let sel_f_batch = selected_file.clone();
        let if_b = img_file.clone(); let ibd_b = img_batch_dir.clone(); let strip_b = img_strip_box.clone(); let pic_b = img_pic.clone(); let info_b = img_info_lbl.clone(); let rp_b = refresh_preview.clone();
        img_batch_btn.connect_clicked(move |_| {
            let dlg = gtk::FileDialog::builder().title(if is_ar { "اختر مجلد الصور للتحويل الجماعي" } else { "Select Folder for Batch Conversion" }).build();
            let st = st_b.clone(); let sf_c = sel_f_batch.clone();
            let if_c = if_b.clone(); let ibd_c = ibd_b.clone(); let strip_c = strip_b.clone(); let pic_c = pic_b.clone(); let info_c = info_b.clone(); let rp_c = rp_b.clone();
            dlg.select_folder(Some(&win_b), gio::Cancellable::NONE, move |res| {
                if let Ok(Some(dir)) = res.map(|f| f.path()) {
                    let mut imgs: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|x| x.to_str()).map(|ext| ["png","jpg","jpeg","webp","avif","bmp","tiff","tif"].contains(&ext.to_lowercase().as_str())).unwrap_or(false)).collect();
                    if imgs.is_empty() { st.set_text(if is_ar { "⚠️ لم يتم العثور على صور داخل هذا المجلد." } else { "⚠️ No supported images found in this folder." }); return; }
                    let out_dir = dir.join("FFmpegStudio_Converted"); if let Ok(mut sf) = sf_c.try_borrow_mut() { *sf = Some(out_dir.join("index.png").to_string_lossy().to_string()); }
                    imgs.sort_by(|a, b| natural_key(&a.file_name().and_then(|n| n.to_str()).unwrap_or("")).cmp(&natural_key(&b.file_name().and_then(|n| n.to_str()).unwrap_or(""))));
                    *if_c.borrow_mut() = None; *ibd_c.borrow_mut() = Some(dir.clone());
                    while let Some(ch) = strip_c.first_child() { strip_c.remove(&ch); }
                    let n = imgs.len();
                    for idx in (if n <= 5 { (0..n).collect() } else { vec![0, n/4, n/2, (3*n)/4, n-1] }) {
                        let p = gtk::Picture::for_file(&gio::File::for_path(&imgs[idx])); p.set_size_request(110, 95); p.set_can_shrink(true); strip_c.append(&p);
                    }
                    pic_c.set_visible(false); strip_c.set_visible(true);
                    info_c.set_text(&format!("📁 {} ({} {})", dir.file_name().and_then(|x| x.to_str()).unwrap_or(""), n, if is_ar { "صورة جاهزة — اختر الصيغة ثم اضغط بدء المعالجة بالأسفل" } else { "images ready — pick format then click Start Encoding" }));
                    st.set_text(if is_ar { "✅ تم تحميل المجلد ومعاينة 4 صور — اضغط «بدء المعالجة» بالأسفل." } else { "✅ Folder loaded with 4 previews — click Start Encoding below." });
                    rp_c();
                }
            });
        });
    }
    *late_refresh.borrow_mut() = Some(Rc::new(refresh_preview.clone()));

    // --- Dynamic Encoder Preset Switching ---
    let v_dd_preset = video_dropdown.clone();
    let p_dd_preset = preset_dropdown.clone();
    let p_lbl_preset = preset_label.clone();
    let rp_v = refresh_preview.clone();
    v_dd_preset.connect_selected_notify(move |dd| {
        let codec = get_dropdown_text(dd, "copy").split_whitespace().next().unwrap_or("copy").to_string();
        let mode = detect_preset_mode(&codec);
        let opts = preset_options_for_mode(&mode);
        p_dd_preset.set_model(Some(&StringList::new(&opts)));
        p_dd_preset.set_selected(0);

        match mode {
            PresetMode::None => {
                p_dd_preset.set_sensitive(false);
                p_lbl_preset.set_text((if is_arabic_system() { "سرعة الضغط (غير مدعومة لهذا الترميز):" } else { "Encoding Speed (Not supported for this codec):" }));
            }
            PresetMode::CpuUsed | PresetMode::Rav1eSpeed => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "سرعة الضغط (-cpu-used لـ VPX/AV1):" } else { "Encoding Speed (-cpu-used for VPX/AV1):" }));
            }
            PresetMode::SvtAv1 => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "سرعة الضغط (-preset 0..13 لـ SVT-AV1):" } else { "Encoding Speed (-preset 0..13 for SVT-AV1):" }));
            }
            PresetMode::Nvenc => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "سرعة الضغط (-preset p1..p7 لـ NVENC):" } else { "Encoding Speed (-preset p1..p7 for NVENC):" }));
            }
            PresetMode::QsvPreset => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "سرعة الضغط (-preset لـ Intel QSV):" } else { "Encoding Speed (-preset for Intel QSV):" }));
            }
            PresetMode::VaapiCompression => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "مستوى الضغط (-compression_level لـ VAAPI):" } else { "Compression Level (-compression_level for VAAPI):" }));
            }
            PresetMode::VulkanUsage => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "وضع السرعة/الجودة (-usage لـ Vulkan):" } else { "Encoding Usage (-usage for Vulkan):" }));
            }
            PresetMode::AmfQuality => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "جودة/سرعة الضغط (-quality لـ AMD AMF):" } else { "Encoding Quality/Speed (-quality for AMD AMF):" }));
            }
            PresetMode::StandardPreset => {
                p_dd_preset.set_sensitive(true);
                p_lbl_preset.set_text((if is_arabic_system() { "سرعة الضغط (-preset):" } else { "Encoding Speed (-preset):" }));
            }
        }
        rp_v();
    });

    {
        let sf_t = selected_file.clone(); let win_t = window.clone();
        let ts_e = trim_start_entry.clone(); let te_e = trim_end_entry.clone();
        let tb_c = trim_btn.clone(); let rp_t = refresh_preview.clone();
        trim_btn.connect_clicked(move |_| {
            let Some(path) = sf_t.borrow().clone() else { return; };
            let dur = probe_duration_sec(&path).max(1.0);
            let cur_s = parse_trim_sec(&ts_e.text());
            let cur_e = { let v = parse_trim_sec(&te_e.text()); if v > 0.0 { v.min(dur) } else { dur } };
            let st_val = Rc::new(RefCell::new(cur_s));
            let en_val = Rc::new(RefCell::new(cur_e));
            let dlg = gtk::Window::builder().title(if is_ar { "✂️ استوديو قص الفيديو الدقيق" } else { "✂️ Precision Video Trim Studio" }).transient_for(&win_t).modal(true).default_width(660).build();
            let root = Box::builder().orientation(Orientation::Vertical).spacing(10).margin_top(14).margin_bottom(14).margin_start(14).margin_end(14).build();
            let pic = gtk::Picture::new(); pic.set_size_request(-1, 210); pic.set_can_shrink(true);
            let frame_box = Box::builder().orientation(Orientation::Vertical).css_classes(["card"]).build();
            frame_box.append(&pic); root.append(&frame_box);
            let latest_sec: std::sync::Arc<std::sync::Mutex<Option<f64>>> = std::sync::Arc::new(std::sync::Mutex::new(None));
            let worker_running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let gen_id = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let update_frame = {
                let p_clone = path.clone(); let pic_c = pic.clone();
                let ls_arc = latest_sec.clone(); let wr_arc = worker_running.clone(); let g_arc = gen_id.clone();
                move |sec: f64| {
                    let q_sec = sec.clamp(0.0, dur);
                    let my_gen = g_arc.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let g_chk = g_arc.clone(); let ls_set = ls_arc.clone();
                    let p_bg = p_clone.clone(); let pic_ui = pic_c.clone();
                    let ls_w = ls_arc.clone(); let wr_w = wr_arc.clone(); let wr_poll = wr_arc.clone();
                    glib::timeout_add_local_once(Duration::from_millis(35), move || {
                        if g_chk.load(std::sync::atomic::Ordering::SeqCst) != my_gen { return; }
                        if let Ok(mut g) = ls_set.lock() { *g = Some(q_sec); }
                        if wr_w.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
                        let (tx, rx) = std::sync::mpsc::channel::<std::path::PathBuf>();
                        let wr_done = wr_w.clone();
                        std::thread::spawn(move || {
                            let mut flip = false;
                            while let Some(target) = ls_w.lock().ok().and_then(|mut g| g.take()) {
                                flip = !flip;
                                let out_jpg = std::env::temp_dir().join(if flip { "ffstudio_tp_a.jpg" } else { "ffstudio_tp_b.jpg" });
                                let out_str = out_jpg.to_string_lossy().to_string();
                                let mut cmd = new_std_cmd("ffmpeg");
                                cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-hwaccel", "auto", "-an", "-sn", "-dn", "-threads", "2"]);
                                let pre_seek = (target - 2.5).max(0.0);
                                let fine_seek = (target - pre_seek).max(0.0);
                                if pre_seek >= 0.05 { cmd.args(["-ss", &format!("{:.3}", pre_seek)]); }
                                cmd.args(["-i", &p_bg]);
                                if fine_seek >= 0.02 { cmd.args(["-ss", &format!("{:.3}", fine_seek)]); }
                                cmd.args(["-frames:v", "1", "-vf", "scale=520:-2", "-q:v", "5", &out_str]);
                                if cmd.status().map(|st| st.success()).unwrap_or(false) { let _ = tx.send(out_jpg); }
                            }
                            wr_done.store(false, std::sync::atomic::Ordering::SeqCst);
                        });
                        glib::timeout_add_local(Duration::from_millis(16), move || {
                            while let Ok(jpg) = rx.try_recv() {
                                if let Ok(tex) = gdk::Texture::from_filename(&jpg) { pic_ui.set_paintable(Some(&tex)); }
                            }
                            if !wr_poll.load(std::sync::atomic::Ordering::SeqCst) && rx.try_recv().is_err() {
                                glib::ControlFlow::Break
                            } else { glib::ControlFlow::Continue }
                        });
                    });
                }
            };
            /* SKIP_OLD_WORKER */
            update_frame(cur_s);
            let slider = gtk::Scale::with_range(Orientation::Horizontal, 0.0, dur, 0.04);
            slider.set_increments(0.04, 1.0);
            slider.set_value(cur_s); slider.set_hexpand(true);
            let sld_lbl = Label::new(Some(&fmt_trim_ts(cur_s)));
            let dur_lbl = Label::new(Some(&format!("⏱️ {}", fmt_trim_ts((cur_e - cur_s).max(0.0)))));
            dur_lbl.add_css_class("accent");
            let sld_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).build();
            sld_row.append(&slider); sld_row.append(&sld_lbl); sld_row.append(&dur_lbl); root.append(&sld_row);
            let s_lbl = Label::new(Some(&fmt_trim_ts(cur_s))); s_lbl.add_css_class("heading");
            let e_lbl = Label::new(Some(&fmt_trim_ts(cur_e))); e_lbl.add_css_class("heading");
            {
                let sl_c = sld_lbl.clone(); let uf = update_frame.clone();
                slider.connect_value_changed(move |sc| { let v = sc.value(); sl_c.set_text(&fmt_trim_ts(v)); uf(v); });
            }
            let cap_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).homogeneous(true).build();
            let set_s_btn = Button::with_label(if is_ar { "📍 تعيين كبداية من الشريط" } else { "📍 Set Start from Slider" });
            let set_e_btn = Button::with_label(if is_ar { "🏁 تعيين كنهاية من الشريط" } else { "🏁 Set End from Slider" });
            cap_row.append(&set_s_btn); cap_row.append(&set_e_btn); root.append(&cap_row);
            { let sc = slider.clone(); let sv = st_val.clone(); let sl = s_lbl.clone(); set_s_btn.connect_clicked(move |_| { let v = sc.value(); *sv.borrow_mut() = v; sl.set_text(&fmt_trim_ts(v)); }, ); }
            { let sc = slider.clone(); let ev = en_val.clone(); let el = e_lbl.clone(); set_e_btn.connect_clicked(move |_| { let v = sc.value(); *ev.borrow_mut() = v; el.set_text(&fmt_trim_ts(v)); }, ); }
            for (title, val_rc, lbl_rc) in [(if is_ar { "البداية:" } else { "Start:" }, st_val.clone(), s_lbl.clone()), (if is_ar { "النهاية:" } else { "End:" }, en_val.clone(), e_lbl.clone())] {
                let r = Box::builder().orientation(Orientation::Horizontal).spacing(6).build();
                let t_l = Label::new(Some(title)); t_l.set_width_chars(8); r.append(&t_l); r.append(&lbl_rc);
                let sp = Box::new(Orientation::Horizontal, 0); sp.set_hexpand(true); r.append(&sp);
                for (tag, delta) in [("-10s", -10.0), ("-1s", -1.0), ("-0.1s", -0.1), ("+0.1s", 0.1), ("+1s", 1.0), ("+10s", 10.0)] {
                    let b = Button::with_label(tag); let vr = val_rc.clone(); let lr = lbl_rc.clone(); let sc = slider.clone(); let uf = update_frame.clone();
                    b.connect_clicked(move |_| { let nv = (*vr.borrow() + delta).clamp(0.0, dur); *vr.borrow_mut() = nv; lr.set_text(&fmt_trim_ts(nv)); sc.set_value(nv); uf(nv); });
                    r.append(&b);
                }
                root.append(&r);
            }
                        let pre_row = Box::builder().orientation(Orientation::Horizontal).spacing(6).homogeneous(true).build();
            for (lbl, s_new, e_new) in [
                (if is_ar { "أول 30ث" } else { "First 30s" }, 0.0, 30.0_f64.min(dur)),
                (if is_ar { "أول 1د" } else { "First 1m" }, 0.0, 60.0_f64.min(dur)),
                (if is_ar { "آخر 30ث" } else { "Last 30s" }, (dur - 30.0).max(0.0), dur),
                (if is_ar { "حذف أول 10ث" } else { "Skip 10s" }, 10.0_f64.min(dur), dur),
                (if is_ar { "حذف أول 30ث" } else { "Skip 30s" }, 30.0_f64.min(dur), dur),
            ] {
                let b = Button::with_label(lbl); let sv = st_val.clone(); let ev = en_val.clone(); let sl = s_lbl.clone(); let el = e_lbl.clone(); let uf = update_frame.clone();
                b.connect_clicked(move |_| { *sv.borrow_mut() = s_new; *ev.borrow_mut() = e_new; sl.set_text(&fmt_trim_ts(s_new)); el.set_text(&fmt_trim_ts(e_new)); uf(s_new); });
                pre_row.append(&b);
            }
            root.append(&pre_row);
            let act_row = Box::builder().orientation(Orientation::Horizontal).spacing(8).homogeneous(true).build();
            let apply_b = Button::with_label(if is_ar { "✅ اعتماد القص" } else { "✅ Apply Trim" }); apply_b.add_css_class("suggested-action");
            let clear_b = Button::builder().child(&adw::ButtonContent::builder().icon_name("view-refresh-symbolic").label(if is_ar { "إلغاء القص" } else { "Clear Trim" }).build()).build();
            act_row.append(&apply_b); act_row.append(&clear_b); root.append(&act_row);
            {
                let sv = st_val.clone(); let ev = en_val.clone(); let tse = ts_e.clone(); let tee = te_e.clone(); let tbc = tb_c.clone(); let rpc = rp_t.clone(); let d_c = dlg.clone();
                apply_b.connect_clicked(move |_| {
                    let s_v = *sv.borrow(); let e_v = *ev.borrow();
                    let s_txt = if s_v > 0.01 { fmt_trim_ts(s_v) } else { String::new() };
                    let e_txt = if e_v < dur - 0.05 { fmt_trim_ts(e_v) } else { String::new() };
                    tse.set_text(&s_txt); tee.set_text(&e_txt);
                    if !s_txt.is_empty() || !e_txt.is_empty() { tbc.set_label(&format!("✂️ {} → {}", if s_txt.is_empty() { "00:00:00.00".into() } else { s_txt }, if e_txt.is_empty() { fmt_trim_ts(dur) } else { e_txt })); }
                    else { tbc.set_label(if is_ar { "✂️ قص الفيديو" } else { "✂️ Trim Video" }); }
                    rpc(); d_c.close();
                });
            }
            {
                let tse = ts_e.clone(); let tee = te_e.clone(); let tbc = tb_c.clone(); let rpc = rp_t.clone(); let d_c = dlg.clone();
                clear_b.connect_clicked(move |_| { tse.set_text(""); tee.set_text(""); tbc.set_label(if is_ar { "✂️ قص الفيديو" } else { "✂️ Trim Video" }); rpc(); d_c.close(); });
            }
            dlg.set_child(Some(&root)); dlg.present();
        });
    }
    let update_chroma_warn: Rc<dyn Fn()> = {
        let v_w = video_dropdown.clone();
        let c_w = chroma_dd.clone();
        let p_w = pix_dd.clone();
        let sf_w = selected_file.clone();
        let vf_w = vf_chain_entry.clone();
        let sm_w = sub_mode.clone();
        let se_w = sub_en.clone();
        let tc_w = track_checks.clone();
        let box_w = chroma_warn.clone();
        let txt_w = warn_lbl.clone();
        Rc::new(move || {
            let vc_raw = get_dropdown_text(&v_w, "");
            let vc_txt = vc_raw.trim_start_matches("[GPU]").trim().split_whitespace().next().unwrap_or("");
            let ch_sel = c_w.selected();
            let px_sel = p_w.selected();
            let src_10 = sf_w.borrow().as_deref().map(is_source_10bit).unwrap_or(false);
            let want_10 = px_sel == 1 || (px_sel == 3 && src_10);
            let want_hi_bit = want_10 || px_sel == 2;
            let has_burn_sub = sm_w.selected() == 1 && (!se_w.text().trim().is_empty() || tc_w.borrow().iter().any(|c| c.is_active()));
            let has_vf = !vf_w.text().trim().is_empty() || has_burn_sub;

            if vc_txt == "copy" && has_vf {
                txt_w.set_text(if is_ar {
                    "ℹ️ تنبيه: وضع (copy) لا يدعم تطبيق فلاتر الفيديو أو حرق الترجمة — سيتم الترميز تلقائياً عبر المعالج (libx264) ما لم تختر ترميزاً آخر."
                } else {
                    "ℹ️ Notice: (copy) mode cannot apply video filters or burn subtitles — video will automatically encode via CPU (libx264) unless you pick another encoder."
                });
                box_w.set_visible(true);
            } else if (is_known_hw_encoder(vc_txt) || vc_txt == "libsvtav1") && px_sel == 2 {
                txt_w.set_text(if is_ar {
                    "⚠️ الترميز المختار (كرت الشاشة أو libsvtav1) يدعم حتى 10-bit فقط ولا يدعم 12-bit — اختر 10-bit أو استخدم (libx265 / libaom-av1) لـ 12-bit."
                } else {
                    "⚠️ The selected encoder (GPU or libsvtav1) supports up to 10-bit only (no 12-bit) — choose 10-bit or use (libx265 / libaom-av1) for 12-bit."
                });
                box_w.set_visible(true);
            } else if is_known_hw_encoder(vc_txt) && want_hi_bit && !test_hw_10bit_works(vc_txt) {
                let reason = if px_sel == 3 && src_10 {
                    if is_ar {
                        format!("⚠️ الفيديو المصدر 10-bit، لكن ترميز العتاد ({}) لا يدعم 10-bit على هذا الجهاز — سيتم الإخراج بـ 8-bit؛ اختر (libx265 / libsvtav1) للحفاظ على 10-bit الأصلية.", vc_txt)
                    } else {
                        format!("⚠️ Source video is 10-bit, but hardware encoder ({}) does not support 10-bit here — output will be 8-bit; choose (libx265 / libsvtav1) to preserve 10-bit.", vc_txt)
                    }
                } else if is_ar {
                    format!("⚠️ ترميز العتاد ({}) لا يدعم عمق الألوان 10-bit على هذا الجهاز — سيتم الإخراج بـ 8-bit؛ اختر (libx265 / libsvtav1) للحصول على 10-bit.", vc_txt)
                } else {
                    format!("⚠️ Hardware encoder ({}) does not support 10-bit color depth here — output will be 8-bit; choose (libx265 / libsvtav1) for 10-bit.", vc_txt)
                };
                txt_w.set_text(&reason);
                box_w.set_visible(true);
            } else if ch_sel > 0 && !test_hw_chroma_works(vc_txt, ch_sel) {
                txt_w.set_text(if is_ar {
                    "⚠️ الترميز المختار لا يدعم 4:2:2 أو 4:4:4 على هذا العتاد؛ اختر (libx265 / libx264 / libaom-av1) أو Intel QSV للحصول على 4:2:2 أو 4:4:4."
                } else {
                    "⚠️ The selected encoder does not support 4:2:2 or 4:4:4 here; choose (libx265 / libx264 / libaom-av1) or Intel QSV for 4:2:2 or 4:4:4."
                });
                box_w.set_visible(true);
            } else {
                box_w.set_visible(false);
            }
        })
    };
    {
        let f1 = update_chroma_warn.clone(); video_dropdown.connect_selected_notify(move |_| f1());
        let f2 = update_chroma_warn.clone(); chroma_dd.connect_selected_notify(move |_| f2());
        let f3 = update_chroma_warn.clone(); pix_dd.connect_selected_notify(move |_| f3());
        let f4 = update_chroma_warn.clone(); vf_chain_entry.connect_changed(move |_| f4());
        let f5 = update_chroma_warn.clone(); sub_mode.connect_selected_notify(move |_| f5());
        let f6 = update_chroma_warn.clone(); sub_en.connect_changed(move |_| f6());
    }
    {
        let (sfv, rp_f) = (sub_font_val.clone(), refresh_preview.clone());
        sub_font_dd.connect_selected_notify(move |dd| {
            if dd.selected() == 0 {
                *sfv.borrow_mut() = String::new();
            } else {
                *sfv.borrow_mut() = get_dropdown_text(dd, "");
            }
            rp_f();
        });
        let rp_b = refresh_preview.clone();
        sub_bold_chk.connect_toggled(move |_| rp_b());
        let rp_i = refresh_preview.clone();
        sub_italic_chk.connect_toggled(move |_| rp_i());
    }
    {
        let rp_ln = refresh_preview.clone();
        loudnorm_chk.connect_toggled(move |_| rp_ln());
    }
    {
        let tested_audio_encs = Rc::new(RefCell::new(std::collections::HashMap::new()));
        let refresh_audio_warn: Rc<dyn Fn()> = {
            let fmt_d = format_dropdown.clone();
            let vid_d = video_dropdown.clone();
            let aud_d = audio_dropdown.clone();
            let br_d = a_bitrate_dd.clone();
            let warn_l = audio_warn_lbl.clone();
            let wf_g = rgb264_fmt_warn.clone();
            let lf_g = rgb264_fmt_lbl.clone();
            let cache = tested_audio_encs.clone();
            Rc::new(move || {
                let is_ar = is_arabic_system();
                let fmt = get_dropdown_text(&fmt_d, "mp4");
                let vid_full = get_dropdown_text(&vid_d, "copy");
                let codec_full = get_dropdown_text(&aud_d, "copy");
                let br_idx = br_d.selected();
                let v_msg = check_video_compat_msg(&fmt, &vid_full, is_ar);
                let a_msg = check_audio_compat_msg(&fmt, &codec_full, br_idx, is_ar);
                if vid_full.split_whitespace().next().unwrap_or("").to_lowercase() != "libx264rgb" {
                    match (&v_msg, &a_msg) {
                        (Some(vm), Some(am)) => {
                            lf_g.set_text(&format!("{}\n{}", vm, am));
                            wf_g.set_visible(true);
                        }
                        (Some(vm), None) => {
                            lf_g.set_text(vm);
                            wf_g.set_visible(true);
                        }
                        (None, Some(am)) => {
                            lf_g.set_text(am);
                            wf_g.set_visible(true);
                        }
                        (None, None) => {
                            wf_g.set_visible(false);
                        }
                    }
                }
                if let Some(msg) = a_msg {
                    warn_l.set_text(&msg);
                    warn_l.set_visible(true);
                    return;
                }
                let raw_c = codec_full.split(" (").next().unwrap_or(&codec_full).trim().to_string();
                let c_test = if raw_c == "opus" { "libopus".to_string() } else { raw_c };
                if c_test.is_empty() || c_test == "copy" || c_test.starts_with("none") {
                    warn_l.set_visible(false);
                    return;
                }
                if let Some(&ok) = cache.borrow().get(&c_test) {
                    if ok {
                        warn_l.set_visible(false);
                    } else {
                        warn_l.set_text(if is_ar {
                            "⚠️ تنبيه العتاد/النظام: هذا الترميز غير مدعوم على عتاد أو نسخة FFmpeg الحالية — يُنصح باختيار aac أو libopus أو flac."
                        } else {
                            "⚠️ Hardware/System Warning: This encoder is not supported on your current hardware/FFmpeg build — try aac, libopus, or flac."
                        });
                        warn_l.set_visible(true);
                    }
                    return;
                }
                warn_l.set_visible(false);
                let c_bg = c_test.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let ok = new_std_cmd("ffmpeg")
                        .args(["-hide_banner", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "0.05", "-c:a", &c_bg, "-f", "null", "-"])
                        .output()
                        .map(|o| o.status.success())
                        .unwrap_or(false);
                    let _ = tx.send((c_bg, ok));
                });
                let aud_d2 = aud_d.clone();
                let warn_l2 = warn_l.clone();
                let cache2 = cache.clone();
                glib::timeout_add_local(std::time::Duration::from_millis(25), move || {
                    match rx.try_recv() {
                        Ok((c_done, ok)) => {
                            cache2.borrow_mut().insert(c_done.clone(), ok);
                            let cur_full = get_dropdown_text(&aud_d2, "copy");
                            let cur_raw = cur_full.split(" (").next().unwrap_or(&cur_full).trim();
                            let cur_c = if cur_raw == "opus" { "libopus" } else { cur_raw };
                            if cur_c == c_done && !ok {
                                warn_l2.set_text(if is_arabic_system() {
                                    "⚠️ تنبيه العتاد/النظام: هذا الترميز غير مدعوم على عتاد أو نسخة FFmpeg الحالية — يُنصح باختيار aac أو libopus أو flac."
                                } else {
                                    "⚠️ Hardware/System Warning: This encoder is not supported on your current hardware/FFmpeg build — try aac, libopus, or flac."
                                });
                                warn_l2.set_visible(true);
                            }
                            glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                        Err(_) => glib::ControlFlow::Break,
                    }
                });
            })
        };
        for d in [&format_dropdown, &video_dropdown, &audio_dropdown, &a_bitrate_dd] {
            let rw = refresh_audio_warn.clone();
            d.connect_selected_notify(move |_| rw());
        }
        refresh_audio_warn();
    }
    for dd in [&format_dropdown, &preset_dropdown, &audio_dropdown, &a_bitrate_dd, &channels_dd, &sample_rate_dd, &volume_dd, &pix_dd, &chroma_dd, &sub_mode, &sub_size, &sub_col, &sub_outline_dd, &sub_shadow_dd] {
        let rp = refresh_preview.clone();
        dd.connect_selected_notify(move |_| rp());
    }
    for en in [
        &output_name_entry,
        &trim_start_entry,
        &trim_end_entry,
        &crf_entry,
        &v_bitrate_entry,
        &fps_entry,
        &extra_v_args,
        &a_bitrate_entry,
        &sample_rate_entry,
        &channels_entry,
        &volume_custom_entry,
        &vf_chain_entry,
        &af_chain_entry,
        &extra_global_args, &sub_en, &sub_delay, &sub_lang,
    ] {
        let rp = refresh_preview.clone();
        en.connect_changed(move |_| rp());
    }

    // --- File Selection & Drag-and-Drop ---
    let set_file_handler = {
        let asc_sf = audio_select_chk.clone();
        let atb_sf = audio_tracks_box.clone();
        let file_lbl = file_label.clone();
        let sel_file = selected_file.clone();
        let info_lbl = media_info_label.clone();
        let pbox = preview_slot.clone();
        let sc_fn = scan_tracks_fn.clone();
        let rp = refresh_preview.clone();
        move |p_str: String| {
            file_lbl.set_text(&format!("{}: {}", if is_ar { "المصدر" } else { "Source" }, p_str));
            let mut out_lines = Vec::new();
            if let Ok(meta) = std::fs::metadata(&p_str) {
                let mb = meta.len() as f64 / 1048576.0;
                if is_ar {
                    out_lines.push(format!("<b>الحجم:</b> \u{2066}{:.1} MB\u{2069}", mb));
                } else {
                    out_lines.push(format!("<b>Size:</b> {:.1} MB", mb));
                }
            }
            if let Ok(o) = new_std_cmd("ffprobe").args(["-v","error","-show_entries","format=duration:stream=index,codec_type,codec_name,width,height,r_frame_rate,sample_rate,channels,bit_rate:stream_tags=language,title","-of","default=noprint_wrappers=1",&p_str]).output() {
                let mut streams = Vec::new(); let mut cur = std::collections::HashMap::new(); let mut in_st = false;
                for ln in String::from_utf8_lossy(&o.stdout).lines() {
                    if let Some((k, v)) = ln.split_once('=') {
                        if k == "duration" {
                            if let Ok(d) = v.parse::<f64>() {
                                if is_ar {
                                    out_lines.push(format!("⌛ <b>المدة:</b> \u{2066}{:02}:{:02}\u{2069}", (d as u64)/60, (d as u64)%60));
                                } else {
                                    out_lines.push(format!("⌛ <b>Duration:</b> {:02}:{:02}", (d as u64)/60, (d as u64)%60));
                                }
                            }
                        }
                        else if k == "index" { if in_st && !cur.is_empty() { streams.push(cur.clone()); cur.clear(); } in_st = true; }
                        else if in_st { cur.insert(k.to_string(), v.to_string()); }
                    }
                }
                if in_st && !cur.is_empty() { streams.push(cur); }
                let mut subs = Vec::new();
                for st in streams {
                    let tp = st.get("codec_type").map(|x| x.as_str()).unwrap_or("");
                    let cd = st.get("codec_name").map(|x| x.to_uppercase()).unwrap_or_default();
                    if tp == "video" {
                        let w = st.get("width").cloned().unwrap_or_default(); let h = st.get("height").cloned().unwrap_or_default();
                        let mut fps_s = String::new();
                        if let Some((n, d)) = st.get("r_frame_rate").and_then(|x| x.split_once('/')) { if let (Ok(nf), Ok(df)) = (n.parse::<f64>(), d.parse::<f64>()) { if df > 0.0 { fps_s = format!(" | {:.2} fps", nf/df); } } }
                        if is_ar {
                            out_lines.push(format!("\n🎬 <b>الفيديو:</b>\n   \u{200F}\u{2066}{} | {}×{}{}\u{2069}", cd, w, h, fps_s));
                        } else {
                            out_lines.push(format!("\n🎬 <b>Video:</b>\n   {} | {}×{}{}", cd, w, h, fps_s));
                        }
                    } else if tp == "audio" {
                        let lg = st.get("TAG:language").cloned().unwrap_or_default(); let sr = st.get("sample_rate").cloned().unwrap_or_default();
                        let ch = st.get("channels").cloned().unwrap_or_default();
                        let br = st.get("bit_rate").and_then(|x| x.parse::<u64>().ok()).map(|b| format!(" | {} kbps", b / 1000)).unwrap_or_default();
                        if is_ar {
                            let lg_tag = if lg.is_empty() { String::new() } else { format!(" (\u{2066}{}\u{2069})", lg) };
                            out_lines.push(format!("\n🔊 <b>الصوت{}:</b>\n   \u{200F}\u{2066}{} | {} Hz | {} ch{}\u{2069}", lg_tag, cd, sr, ch, br));
                        } else {
                            out_lines.push(format!("\n🔊 <b>Audio ({}):</b>\n   {} | {} Hz | {} ch{}", lg, cd, sr, ch, br));
                        }
                    } else if tp == "subtitle" {
                        let lg = st.get("TAG:language").cloned().unwrap_or_else(|| "und".into()); let ti = st.get("TAG:title").cloned().unwrap_or_default();
                        subs.push(format!("\u{2066}{} {} [{}]\u{2069}", gtk::glib::markup_escape_text(&lg), gtk::glib::markup_escape_text(&ti), cd));
                    }
                }
                if !subs.is_empty() {
                    if is_ar {
                        out_lines.push(format!("\n💬 <b>الترجمات ({}):</b>", subs.len()));
                    } else {
                        out_lines.push(format!("\n💬 <b>Subtitles ({}):</b>", subs.len()));
                    }
                    for sb in subs { out_lines.push(format!("   {}{}", if is_ar { "\u{200F}" } else { "" }, sb)); }
                }
            }
            info_lbl.set_direction(if is_ar { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr });
            info_lbl.set_hexpand(true);
            info_lbl.set_xalign(0.0);
            info_lbl.set_halign(gtk::Align::Fill);
            info_lbl.set_justify(gtk::Justification::Left);
            info_lbl.set_margin_start(12);
            info_lbl.set_margin_end(12);
            info_lbl.set_margin_top(10);
            info_lbl.set_margin_bottom(10);
            info_lbl.set_markup(&format!("<span size='large'>{}</span>", out_lines.join("\n")));
            let vpath_owned = p_str.clone();
            let pbox_c = pbox.clone();
            while let Some(c) = pbox_c.first_child() { pbox_c.remove(&c); }
            let loading = Label::new(Some(if is_ar { "⏳ جاري استخراج لقطات المعاينة..." } else { "⏳ Generating preview frames..." }));
            loading.set_vexpand(true);
            pbox_c.append(&loading);
            let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
            std::thread::spawn(move || { let _ = tx.send(extract_video_thumbnails(&vpath_owned)); });
            glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                match rx.try_recv() {
                    Ok(imgs) => {
                        let imgs: Vec<PathBuf> = imgs.into_iter().filter(|p| std::fs::metadata(p).map(|m| m.len() > 256).unwrap_or(false)).collect();
                        while let Some(c) = pbox_c.first_child() { pbox_c.remove(&c); }
                        if imgs.is_empty() {
                            let no_img = Label::new(Some(if is_ar { "ملف صوتي أو بدون إطارات" } else { "Audio or no frames" }));
                            no_img.set_vexpand(true);
                            pbox_c.append(&no_img);
                        } else {
                            let grid = gtk::Grid::builder()
                                .row_spacing(4)
                                .column_spacing(4)
                                .row_homogeneous(true)
                                .column_homogeneous(true)
                                .halign(gtk::Align::Fill)
                                .valign(gtk::Align::Fill)
                                .vexpand(true)
                                .hexpand(true)
                                .margin_top(4)
                                .margin_bottom(4)
                                .margin_start(4)
                                .margin_end(4)
                                .build();
                            for (i, img_p) in imgs.iter().enumerate() {
                                let pic = gtk::Picture::for_file(&gio::File::for_path(img_p));
                                pic.set_content_fit(gtk::ContentFit::Cover);
                                pic.set_can_shrink(true);
                                pic.set_size_request(-1, -1);
                                pic.set_hexpand(true);
                                pic.set_vexpand(true);
                                grid.attach(&pic, (i % 2) as i32, (i / 2) as i32, 1, 1);
                            }
                            pbox_c.append(&grid);
                        }
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(_) => glib::ControlFlow::Break,
                }
            });
            let multi_audio = probe_audio_tracks(&p_str, is_ar).len() > 1;
            asc_sf.set_active(false);
            asc_sf.set_sensitive(multi_audio);
            atb_sf.set_visible(false);
            *sel_file.borrow_mut() = Some(p_str);
            update_chroma_warn();
            rp();
        }
    };

    let apply_selected_paths = {
        let setter = set_file_handler.clone();
        let sf_list = selected_files.clone();
        let flbl = file_label.clone();
        let ilbl = media_info_label.clone();
        move |paths: Vec<String>| {
            if paths.is_empty() {
                return;
            }
            if paths.len() == 1 {
                *sf_list.borrow_mut() = paths.clone();
                setter(paths[0].clone());
            } else {
                let total = paths.len();
                let first = paths[0].clone();
                *sf_list.borrow_mut() = paths.clone();
                setter(first);
                let names: Vec<String> = paths.iter().enumerate().map(|(idx, p)| {
                    let fname = std::path::Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or(p);
                    format!("{}. {}", idx + 1, gtk::glib::markup_escape_text(fname))
                }).collect();
                flbl.set_text(&if is_ar {
                    format!("📦 وضع التحويل المتعدد ({} ملفات محددة)", total)
                } else {
                    format!("📦 Batch Queue Mode ({} files selected)", total)
                });
                let prev_markup = ilbl.label().to_string();
                let list_hdr = if is_ar {
                    format!("<b>📦 قائمة الملفات ({}):</b>", total)
                } else {
                    format!("<b>📦 Batch Queue ({} files):</b>", total)
                };
                ilbl.set_markup(&format!("<span size='large'>{}</span>\n{}\n{}", list_hdr, names.join("\n"), prev_markup));
            }
        }
    };

    let drop_target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let apply_dnd = apply_selected_paths.clone();
    let vs_dnd = view_stack.clone(); let if_dnd = img_file.clone(); let pic_dnd = img_pic.clone(); let info_dnd = img_info_lbl.clone(); let rp_dnd = refresh_preview.clone();
    drop_target.connect_drop(move |_, value, _, _| {
        if let Ok(flist) = value.get::<gdk::FileList>() {
            let paths: Vec<String> = flist.files().into_iter().filter_map(|f| f.path().map(|p| p.to_string_lossy().to_string())).collect();
            if paths.is_empty() {
                return false;
            }
            if vs_dnd.visible_child_name().as_deref() == Some("images") {
                let p_str = paths[0].clone();
                let path = std::path::PathBuf::from(&p_str);
                *if_dnd.borrow_mut() = Some(p_str.clone());
                pic_dnd.set_filename(Some(&path));
                let sz_kb = std::fs::metadata(&path).map(|m| m.len() / 1024).unwrap_or(0);
                let probe = new_std_cmd("ffprobe").args(["-v","error","-select_streams","v:0","-show_entries","stream=width,height,codec_name","-of","csv=p=0",&p_str]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                info_dnd.set_text(&format!("🖼️ {}\n📐 {}  |  💾 {} KB", path.file_name().and_then(|n| n.to_str()).unwrap_or(""), if probe.is_empty() { "Image".into() } else { probe }, sz_kb));
                rp_dnd();
            } else {
                apply_dnd(paths);
            }
            return true;
        }
        false
    });
    window.add_controller(drop_target);

    let win_out_dir = window.downgrade();
    let out_en_pick = output_name_entry.clone();
    out_pick_dir_btn.connect_clicked(move |_| {
        if let Some(win) = win_out_dir.upgrade() {
            let dialog = FileDialog::builder()
                .title(if is_arabic_system() { "اختر مجلد الحفظ" } else { "Select Output Folder" })
                .build();
            let en = out_en_pick.clone();
            dialog.select_folder(Some(&win), gio::Cancellable::NONE, move |res| {
                if let Ok(folder) = res {
                    if let Some(path) = folder.path() {
                        en.set_text(&path.to_string_lossy());
                    }
                }
            });
        }
    });
    let out_en_clr = output_name_entry.clone();
    out_clear_btn.connect_clicked(move |_| {
        out_en_clr.set_text("");
    });

    let window_weak = window.downgrade();
    let apply_btn = apply_selected_paths.clone();
    select_btn.connect_clicked(move |_| {
        if let Some(win) = window_weak.upgrade() {
            let dialog = FileDialog::builder().title((if is_arabic_system() { "اختر ملفاً أو عدة ملفات" } else { "Select One or Multiple Media Files" })).build();
            let setter = apply_btn.clone();
            dialog.open_multiple(Some(&win), gio::Cancellable::NONE, move |res| {
                if let Ok(list_model) = res {
                    let mut paths = Vec::new();
                    for i in 0..list_model.n_items() {
                        if let Some(file) = list_model.item(i).and_downcast::<gio::File>() {
                            if let Some(path) = file.path() {
                                paths.push(path.to_string_lossy().to_string());
                            }
                        }
                    }
                    setter(paths);
                }
            });
        }
    });

    let (b_args_c, cmd_en_c, st_lbl_c) =
        (build_args.clone(), cmd_entry.clone(), status_label.clone());
    build_cmd_btn.connect_clicked(move |_| {
        if let Some(args) = b_args_c() {
            cmd_en_c.set_text(&format_cmd_preview(&args));
            st_lbl_c.set_text((if is_arabic_system() { "تم تحديث الأمر من الحقول." } else { "Command refreshed from fields." }));
        } else {
            st_lbl_c.set_text((if is_arabic_system() { "⚠️ اختر ملف مصدر أولاً!" } else { "⚠️ Please select a source file first!" }));
        }
    });

    let was_cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let batch_active: Rc<RefCell<Option<(usize, usize)>>> = Rc::new(RefCell::new(None));
    let running_cancel = running_child.clone();
    let wc_cancel = was_cancelled.clone();
    let bq_cancel = batch_queue.clone();
    let ba_cancel = batch_active.clone();
    let st_lbl_cancel = status_label.clone();
    cancel_btn.connect_clicked(move |_| {
        wc_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        bq_cancel.borrow_mut().clear();
        *ba_cancel.borrow_mut() = None;
        if let Ok(mut guard) = running_cancel.lock() {
            if let Some(ref mut child) = *guard {
                use std::io::Write;
                if let Some(ref mut stdin) = child.stdin { let _ = stdin.write_all(b"q\n"); let _ = stdin.flush(); } else { let _ = child.kill(); }
                st_lbl_cancel.set_text((if is_arabic_system() { "تم إيقاف التحويل." } else { "Encoding cancelled." }));
            }
        }
    });

    let (cmd_en_r, st_lbl_r, p_bar_r, c_btn_r, x_btn_r, sel_r, sel_files_r, bq_r, ba_r, bargs_r, run_r) = (
        cmd_entry.clone(),
        status_label.clone(),
        progress_bar.clone(),
        convert_btn.clone(),
        cancel_btn.clone(),
        selected_file.clone(),
        selected_files.clone(),
        batch_queue.clone(),
        batch_active.clone(),
        build_args.clone(),
        running_child.clone(),
    );

    let vs_c2 = view_stack.clone(); let ibd_c2 = img_batch_dir.clone(); let bia_c2 = build_img_args.clone(); let wc_c2 = was_cancelled.clone();
    convert_btn.connect_clicked(move |_| {
        if vs_c2.visible_child_name().as_deref() == Some("images") {
            if let Some(dir) = ibd_c2.borrow().clone() {
                let mut imgs: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|x| x.to_str()).map(|ext| ["png","jpg","jpeg","webp","avif","bmp","tiff","tif"].contains(&ext.to_lowercase().as_str())).unwrap_or(false)).collect();
                if imgs.is_empty() { return; }
                imgs.sort_by(|a, b| natural_key(&a.file_name().and_then(|n| n.to_str()).unwrap_or("")).cmp(&natural_key(&b.file_name().and_then(|n| n.to_str()).unwrap_or(""))));
                let out_dir = dir.join("FFmpegStudio_Converted"); let _ = std::fs::create_dir_all(&out_dir);
                let jobs: Vec<_> = imgs.iter().filter_map(|p| bia_c2(Some(&p.to_string_lossy()), Some(&out_dir))).collect();
                let total = jobs.len(); wc_c2.store(false, std::sync::atomic::Ordering::SeqCst);
                c_btn_r.set_sensitive(false); x_btn_r.set_sensitive(true); x_btn_r.add_css_class("destructive-action"); p_bar_r.set_fraction(0.0);
                let (tx, rx) = std::sync::mpsc::channel::<(usize, usize, bool)>();
                let wc_t = wc_c2.clone(); let run_t = run_r.clone();
                std::thread::spawn(move || {
                    for (i, ja) in jobs.into_iter().enumerate() {
                        if wc_t.load(std::sync::atomic::Ordering::SeqCst) { let _ = tx.send((i, total, true)); return; }
                        if let Ok(ch) = new_std_cmd("ffmpeg").args(&ja).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
                            if let Ok(mut g) = run_t.lock() { *g = Some(ch); }
                            while let Ok(mut g) = run_t.lock() {
                                if wc_t.load(std::sync::atomic::Ordering::SeqCst) { if let Some(ref mut c) = *g { let _ = c.kill(); } let _ = tx.send((i, total, true)); return; }
                                if g.as_mut().map(|c| c.try_wait().ok().flatten().is_some()).unwrap_or(true) { break; }
                                drop(g); std::thread::sleep(std::time::Duration::from_millis(25));
                            }
                            if let Ok(mut g) = run_t.lock() { *g = None; }
                        }
                        let _ = tx.send((i + 1, total, false));
                    }
                });
                let pb_u = p_bar_r.clone(); let st_u = st_lbl_r.clone(); let cb_u = c_btn_r.clone(); let xb_u = x_btn_r.clone();
                glib::timeout_add_local(Duration::from_millis(50), move || {
                    while let Ok((done, tot, canc)) = rx.try_recv() {
                        if canc || done >= tot {
                            cb_u.set_sensitive(true); xb_u.set_sensitive(false); xb_u.remove_css_class("destructive-action");
                            if canc { pb_u.set_fraction(0.0); st_u.set_text(if is_arabic_system() { "تم إيقاف تحويل مجلد الصور." } else { "Batch image conversion cancelled." }); }
                            else { pb_u.set_fraction(1.0); st_u.set_text(&format!("✅ {} ({}/{})", if is_arabic_system() { "اكتمل تحويل مجلد الصور!" } else { "Batch images completed!" }, done, tot)); }
                            return glib::ControlFlow::Break;
                        }
                        let f = done as f64 / tot.max(1) as f64; pb_u.set_fraction(f); pb_u.set_text(Some(&format!("{:.0}%", f * 100.0)));
                        st_u.set_text(&format!("🖼️ {} / {}", done, tot));
                    }
                    glib::ControlFlow::Continue
                });
                return;
            }
        }
        let files_now = sel_files_r.borrow().clone();
        if files_now.len() > 1 && ba_r.borrow().is_none() && bq_r.borrow().is_empty() {
            let total = files_now.len();
            *sel_r.borrow_mut() = Some(files_now[0].clone());
            *ba_r.borrow_mut() = Some((1, total));
            let mut q = bq_r.borrow_mut();
            q.clear();
            for (idx, p) in files_now.into_iter().enumerate().skip(1) {
                q.push_back((idx + 1, total, p));
            }
            if let Some(a0) = bargs_r() {
                cmd_en_r.set_text(&format_cmd_preview(&a0));
            }
        }
        let cur_batch = *ba_r.borrow();
        let manual_cmd = cmd_en_r.text().trim().to_string();
        let args: Vec<String> = if manual_cmd.starts_with("ffmpeg ") {
            parse_shell_args(manual_cmd.strip_prefix("ffmpeg ").unwrap_or(""))
        } else {
            match build_args() {
                Some(a) => {
                    cmd_en_r.set_text(&format_cmd_preview(&a));
                    a
                }
                None => {
                    st_lbl_r.set_text((if is_arabic_system() { "⚠️ اختر ملف مصدر أولاً!" } else { "⚠️ Please select a source file first!" }));
                    return;
                }
            }
        };

        let mut exec_args = vec![
            "-progress".to_string(),
            "pipe:1".to_string(),
            "-nostats".to_string(),
        ];
        exec_args.extend(args);

        let total_dur = sel_r
            .borrow()
            .as_ref()
            .map(|p| get_media_duration(p))
            .unwrap_or(0.0);
        let src_fps: f64 = sel_r
            .borrow()
            .as_ref()
            .and_then(|p| {
                new_std_cmd("ffprobe")
                    .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=r_frame_rate", "-of", "default=noprint_wrappers=1:nokey=1", p])
                    .output()
                    .ok()
            })
            .and_then(|o| {
                let txt = String::from_utf8_lossy(&o.stdout).trim().to_string();
                let (n, d) = txt.split_once('/')?;
                let nf: f64 = n.parse().ok()?;
                let df: f64 = d.parse().ok()?;
                if df > 0.0 && nf > 0.0 { Some(nf / df) } else { None }
            })
            .unwrap_or(24.0);

        p_bar_r.set_fraction(0.0);
        st_lbl_r.set_text((if is_arabic_system() { "⏳ جاري المعالجة..." } else { "⏳ Processing..." }));
        c_btn_r.set_sensitive(false);
        x_btn_r.set_sensitive(true);

        let (tx, rx) = mpsc::channel::<ProgressMsg>();
        was_cancelled.store(false, std::sync::atomic::Ordering::SeqCst);
        let run_thread = run_r.clone();
        let wc_thread = was_cancelled.clone();

        std::thread::spawn(move || {
            let mut child = match new_std_cmd("ffmpeg")
                .args(&exec_args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(c) => c,
                Err(e) => {
                    cleanup_ffstudio_temp_files();
                    let _ = tx.send(ProgressMsg::Done(Err(format!("{}: {}", if is_arabic_system() { "فشل التشغيل" } else { "Launch failed" }, e))));
                    return;
                }
            };

            let stdout = child.stdout.take();
            let stderr = child.stderr.take();

            let stderr_handle = std::thread::spawn(move || {
                let mut tail = std::collections::VecDeque::with_capacity(12);
                if let Some(err) = stderr {
                    for line in BufReader::new(err).lines().map_while(Result::ok) {
                        if tail.len() == 10 {
                            tail.pop_front();
                        }
                        tail.push_back(line);
                    }
                }
                tail.into_iter().collect::<Vec<_>>().join("\n")
            });

            if let Ok(mut guard) = run_thread.lock() {
                *guard = Some(child);
            }

            let mut last_ui_tick = std::time::Instant::now() - std::time::Duration::from_secs(1);
            let mut cur_speed = String::new();
            let mut cur_frame: u64 = 0;
            let mut last_valid_time: f64 = 0.0;
            if let Some(out) = stdout {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if let Some(fr_str) = line.strip_prefix("frame=") {
                        if let Ok(fr) = fr_str.trim().parse::<u64>() {
                            cur_frame = fr;
                        }
                    } else if let Some(sp) = line.strip_prefix("speed=") {
                        let sp_t = sp.trim();
                        if !sp_t.is_empty() && sp_t != "N/A" {
                            cur_speed = sp_t.to_string();
                        }
                    }
                    if let Some(us_str) = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")) {
                        if let Ok(us) = us_str.trim().parse::<f64>() {
                            if us > 0.0 {
                                last_valid_time = us / 1_000_000.0;
                            }
                        }
                    } else if let Some(t_str) = line.strip_prefix("out_time=") {
                        let parts: Vec<&str> = t_str.trim().split(':').collect();
                        if parts.len() == 3 {
                            if let (Ok(h), Ok(m), Ok(sec)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>(), parts[2].parse::<f64>()) {
                                let t_val = h * 3600.0 + m * 60.0 + sec;
                                if t_val > 0.0 {
                                    last_valid_time = t_val;
                                }
                            }
                        }
                    }
                    let mut cur_opt: Option<f64> = None;
                    if line.starts_with("progress=") || line.starts_with("out_time") {
                        if last_valid_time > 0.0 {
                            cur_opt = Some(last_valid_time);
                        } else if cur_frame > 0 && src_fps > 0.0 {
                            cur_opt = Some((cur_frame as f64) / src_fps);
                        }
                    }
                    if let Some(cur) = cur_opt {
                        if last_ui_tick.elapsed().as_millis() >= 250 {
                            last_ui_tick = std::time::Instant::now();
                            let sp_txt = if cur_speed.is_empty() { String::new() } else { format!(" | {}", cur_speed) };
                            if total_dur > 0.0 {
                                let ratio = (cur / total_dur).clamp(0.0, 1.0);
                                let msg = if is_arabic_system() {
                                    format!("التقدم: {:.1}% (\u{2066}{:02}:{:02} / {:02}:{:02}\u{2069}){}", ratio * 100.0, (cur as u64)/60, (cur as u64)%60, (total_dur as u64)/60, (total_dur as u64)%60, sp_txt)
                                } else {
                                    format!("Progress: {:.1}% ({:02}:{:02} / {:02}:{:02}){}", ratio * 100.0, (cur as u64)/60, (cur as u64)%60, (total_dur as u64)/60, (total_dur as u64)%60, sp_txt)
                                };
                                let _ = tx.send(ProgressMsg::Progress(ratio, msg));
                            } else {
                                let msg = if is_arabic_system() {
                                    format!("جاري المعالجة: {:02}:{:02}{}", (cur as u64)/60, (cur as u64)%60, sp_txt)
                                } else {
                                    format!("Encoding: {:02}:{:02}{}", (cur as u64)/60, (cur as u64)%60, sp_txt)
                                };
                                let _ = tx.send(ProgressMsg::Progress(0.0, msg));
                            }
                        }
                    }
                }
            }

            let wait_res = if let Ok(mut guard) = run_thread.lock() {
                guard.take().map(|mut c| c.wait())
            } else {
                None
            };

            let err_str = stderr_handle.join().unwrap_or_default();

            match wait_res {
                Some(Ok(status)) if status.success() || (!wc_thread.load(std::sync::atomic::Ordering::SeqCst) && err_str.contains("muxing overhead:")) => {
                    let msg = if wc_thread.load(std::sync::atomic::Ordering::SeqCst) { if is_arabic_system() { "تم إيقاف التحويل (Exiting normally, received 'q') — تم حفظ الجزء المحوّل بنجاح." } else { "Exiting normally, received quit ('q') — Partial output saved cleanly." } } else if is_arabic_system() { "✅ اكتمل التحويل بنجاح!" } else { "✅ Encoding completed successfully!" }; let _ = tx.send(ProgressMsg::Done(Ok(msg.to_string())));
                }
                Some(Ok(_)) => {
                    let last: Vec<&str> = err_str.lines().rev().take(4).collect();
                    let joined = last.into_iter().rev().collect::<Vec<&str>>().join("
");
                    let _ = tx.send(ProgressMsg::Done(Err(format!("{}\n{}", if is_arabic_system() { "[X] توقف أو خطأ:" } else { "[X] Stopped or Error:" }, joined))));
                }
                _ => {
                    let _ = tx.send(ProgressMsg::Done(Err((if is_arabic_system() { "[X] تعذر إتمام العملية." } else { "[X] Operation failed." }).to_string())));
                }
            }
        });

        let (pb, sl, cb, xb, bq_done, ba_done, sel_done, cmd_done, bargs_done, wc_done) = (
            p_bar_r.clone(),
            st_lbl_r.clone(),
            c_btn_r.clone(),
            x_btn_r.clone(),
            bq_r.clone(),
            ba_r.clone(),
            sel_r.clone(),
            cmd_en_r.clone(),
            bargs_r.clone(),
            was_cancelled.clone(),
        );
        glib::timeout_add_local(Duration::from_millis(50), move || {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ProgressMsg::Progress(r, t) => {
                        pb.set_fraction(r);
                        pb.set_show_text(true);
                        if r > 0.0 {
                            pb.set_text(Some(&format!("{:.1}%", r * 100.0)));
                        }
                        if let Some((bi, bt)) = cur_batch {
                            sl.set_text(&format!("📦 [{}/{}] {}", bi, bt, t));
                        } else {
                            sl.set_text(&t);
                        }
                    }
                    ProgressMsg::Done(res) => {
                        match res {
                            Ok(ok) => {
                                let next_item = if !wc_done.load(std::sync::atomic::Ordering::SeqCst) {
                                    bq_done.borrow_mut().pop_front()
                                } else {
                                    bq_done.borrow_mut().clear();
                                    None
                                };
                                if let Some((ni, nt, next_path)) = next_item {
                                    *sel_done.borrow_mut() = Some(next_path);
                                    *ba_done.borrow_mut() = Some((ni, nt));
                                    if let Some(na) = bargs_done() {
                                        cmd_done.set_text(&format_cmd_preview(&na));
                                    }
                                    cb.set_sensitive(true);
                                    cb.emit_clicked();
                                } else {
                                    *ba_done.borrow_mut() = None;
                                    cb.set_sensitive(true);
                                    xb.set_sensitive(false);
                                    pb.set_fraction(1.0);
                                    pb.set_text(Some("100%"));
                                    if let Some((_, bt)) = cur_batch {
                                        if !wc_done.load(std::sync::atomic::Ordering::SeqCst) {
                                            sl.set_text(&if is_arabic_system() {
                                                format!("✅ [{}/{}] اكتمل تحويل جميع الملفات بنجاح!", bt, bt)
                                            } else {
                                                format!("✅ [{}/{}] All {} files encoded successfully!", bt, bt, bt)
                                            });
                                        } else {
                                            sl.set_text(&ok);
                                        }
                                    } else {
                                        sl.set_text(&ok);
                                    }
                                }
                            }
                            Err(err) => {
                                bq_done.borrow_mut().clear();
                                *ba_done.borrow_mut() = None;
                                cb.set_sensitive(true);
                                xb.set_sensitive(false);
                                sl.set_text(&err);
                            }
                        }
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    });

    let main_vbox = Box::builder().orientation(Orientation::Vertical).build();
    view_stack.set_vexpand(true);
    main_vbox.append(&view_stack);
    main_vbox.append(&bottom_box);

    let bottom_switcher = adw::ViewSwitcherBar::builder()
        .stack(&view_stack)
        .reveal(false)
        .build();
    let win_title = adw::WindowTitle::new("FFmpeg Studio", "");
    let bp = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        780.0,
        adw::LengthUnit::Px,
    ));
    bp.add_setter(&header, "title-widget", Some(&win_title.to_value()));
    bp.add_setter(&bottom_switcher, "reveal", Some(&true.to_value()));
    bp.add_setter(&action_bar, "orientation", Some(&Orientation::Vertical.to_value()));
    bp.add_setter(&buttons_row, "halign", Some(&gtk::Align::Center.to_value()));
    bp.add_setter(&status_label, "halign", Some(&gtk::Align::Center.to_value()));
    window.add_breakpoint(bp);

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header);
    toolbar_view.add_bottom_bar(&bottom_switcher);
    toolbar_view.set_content(Some(&main_vbox));

    window.set_content(Some(&toolbar_view));
    {
        let run_on_close = running_child.clone();
        window.connect_close_request(move |_| {
            if let Ok(mut guard) = run_on_close.lock() {
                if let Some(mut child) = guard.take() {
                    let _ = child.kill();
                }
            }
            glib::Propagation::Proceed
        });
    }
    window.present();
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_01_trim_and_time_utils() {
        assert!((parse_trim_sec("01:02:03.5") - 3723.5).abs() < 0.001);
        assert!((parse_trim_sec("02:30") - 150.0).abs() < 0.001);
        assert!((parse_trim_sec("45.25") - 45.25).abs() < 0.001);
        assert_eq!(fmt_trim_ts(3723.5), "01:02:03.50");
    }

    #[test]
    fn test_02_shell_args_and_paths() {
        let args = parse_shell_args(r#"-vf "scale=1920:1080,subtitles='my file.srt'" -crf 20"#);
        assert_eq!(args, vec!["-vf", "scale=1920:1080,subtitles='my file.srt'", "-crf", "20"]);
        assert_eq!(build_default_output_path("/tmp/video.mp4", "mkv"), "/tmp/video(1).mkv");
        assert!(escape_sub("C:\\sub:file's.srt").contains("\\:"));
    }

    #[test]
    fn test_03_container_video_compat() {
        assert!(check_video_compat_msg("mp4", "libx264", false).is_none());
        assert!(check_video_compat_msg("mp4", "prores_ks", false).is_some());
        assert!(check_video_compat_msg("webm", "libvpx-vp9", false).is_none());
        assert!(check_video_compat_msg("webm", "libx264", false).is_some());
        assert!(check_video_compat_msg("gif", "gif", false).is_none());
        assert!(check_video_compat_msg("gif", "libx264", false).is_some());
        assert!(check_video_compat_msg("avif", "libsvtav1", false).is_none());
    }

    #[test]
    fn test_04_container_audio_compat() {
        assert!(check_audio_compat_msg("mp4", "aac", 4, false).is_none());
        assert!(check_audio_compat_msg("mp4", "pcm_s16le", 4, false).is_some());
        assert!(check_audio_compat_msg("webm", "libopus", 4, false).is_none());
        assert!(check_audio_compat_msg("webm", "aac", 4, false).is_some());
        assert!(check_audio_compat_msg("wav", "pcm_s24le", 0, false).is_none());
        assert!(check_audio_compat_msg("wav", "aac", 4, false).is_some());
        assert!(check_audio_compat_msg("mp4", "ac3", 9, false).is_some());
    }

    #[test]
    fn test_05_hw_10bit_and_chroma_rules() {
        assert!(test_hw_10bit_works("libx265"));
        assert!(!test_hw_10bit_works("h264_vaapi"));
        assert!(!test_hw_10bit_works("h264_nvenc"));
        assert!(!test_hw_chroma_works("libsvtav1", 1));
        assert!(!test_hw_chroma_works("hevc_vaapi", 1));
        assert!(!test_hw_chroma_works("hevc_vulkan", 2));
        assert!(test_hw_chroma_works("libx265", 2));
    }

    #[test]
    fn test_06_preset_modes() {
        assert!(matches!(detect_preset_mode("libx264"), PresetMode::StandardPreset));
        assert!(matches!(detect_preset_mode("libsvtav1"), PresetMode::SvtAv1));
        assert!(matches!(detect_preset_mode("librav1e"), PresetMode::Rav1eSpeed));
        assert!(matches!(detect_preset_mode("h264_nvenc"), PresetMode::Nvenc));
        assert!(matches!(detect_preset_mode("hevc_amf"), PresetMode::AmfQuality));
        assert!(matches!(detect_preset_mode("hevc_vaapi"), PresetMode::VaapiCompression));
        assert!(matches!(detect_preset_mode("ffv1"), PresetMode::None));
    }

    #[test]
    fn test_07_live_ffmpeg_and_hw_capabilities() {
        let caps = FfmpegCapabilities::detect();
        assert!(caps.video_encoders.len() > 2, "No video encoders detected");
        assert!(caps.audio_encoders.len() > 2, "No audio encoders detected");
        assert!(!caps.video_filters.is_empty(), "No video filters detected");
        println!("Detected video encoders: {:?}", caps.video_encoders);
    }

    #[test]
    fn test_08_real_hw_encode_pipeline() {
        let caps = FfmpegCapabilities::detect();
        for raw in &caps.video_encoders {
            let enc = raw.split_whitespace().next().unwrap_or("");
            if is_known_hw_encoder(enc) {
                assert!(test_hw_encoder_works(enc), "Hardware encoder failed live encode test: {}", enc);
                println!("Live HW encode OK: {} (10-bit supported: {})", enc, test_hw_10bit_works(enc));
            }
        }
    }
}
