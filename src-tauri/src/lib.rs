/// 通用窗口外壳的 Rust 入口。
///
/// 本文件集中实现「会在本地落盘 / 接触密钥」的所有能力，前端只通过 invoke 拿到结果，
/// 永远看不到 V免签 appSecret，也不会直接写文件系统（避免把密钥/路径逻辑泄漏到 JS 层）。
///
/// 提供的指令（与 src/tauri.ts 一一对应）：
///   - vmq_public_config  对外公开配置（不含 appSecret）
///   - vmq_sign          用 appSecret 计算签名（密钥不离开 Rust）
///   - license_save/load/clear  授权凭证：绑定机器码、防篡改、重启不丢
///   - window_save/load_state    窗口位置/尺寸记忆
///   - settings_save/load        关闭行为（最小化到托盘 / 直接退出）+ 界面语言
///   - set_app_locale            前端切换语言 → 重建托盘菜单（托盘文案不硬编码）
///   - open_devtools     供 F12 / 右键菜单调用（release 下空操作）
///   - vmq_proxy         转发 V免签 API（Rust 侧 reqwest 发起，绕开 WebView/浏览器 CORS 限制）
///
/// 另外在 run() 内：启动时恢复窗口状态、建系统托盘、拦截关闭事件实现「最小化到托盘」。
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{TrayIcon, TrayIconBuilder},
    Manager, WebviewWindow, WindowEvent,
};

// ── V免签 默认凭据（生产可通过环境变量 VMQ_APP_ID / VMQ_APP_SECRET / VMQ_API_HOST 注入）──
// 注意：TASK.md 第 3 项未更新（仍是模板示例值 app_aad7d7f284e6）时必须保留本默认值，不得替换——
// 示例值在 V免签服务端无效，替换成示例值会导致「创建订单失败」。
struct VmqConfig {
    api_host: String,
    app_id: String,
    app_secret: String,
}
fn vmq_config() -> VmqConfig {
    VmqConfig {
        api_host: std::env::var("VMQ_API_HOST").unwrap_or_else(|_| "https://laosanvmianqianzhuanyong1.ifama.top".into()),
        app_id: std::env::var("VMQ_APP_ID").unwrap_or_else(|_| "app_verify00000000".into()),
        app_secret: std::env::var("VMQ_APP_SECRET").unwrap_or_else(|_| "verify0000000000000000000000000000".into()),
    }
}

/// 授权签名盐值：用于把「订单号 + 机器码」绑成不可伪造的凭证（非加密，仅防小白篡改/拷贝）
const LICENSE_SALT: &str = "basewindow-license-salt";

// ==========================================================================
// 离线激活码（英文支付弹窗）—— 规范见项目根目录 yingwenzhifutanchaungduijie.txt
//
// 本模块逻辑【固定不变】：所有以本母版开发的项目共用同一套验证代码与 SECRET，
// 与 Google Apps Script 端的 ACTIVATION_SECRET 保持一致即可，派生项目零改动复用。
// 18 位激活码 = 8 位时间部分（epochMinutes XOR TIME_MASK 的 Base32）
//             + 10 位校验部分（HMAC-SHA256(secret, timePart) 的前 50 bit Base32）
// 首激窗口 24 小时；激活成功后永久有效（授权状态本地落盘，见 license_*）。
// ==========================================================================
const ACTIVATION_SECRET: &str = "CHANGE_THIS_TO_A_LONG_RANDOM_SECRET_2026_8f31c9a7d2e6b4";
const ACTIVATION_TIME_MASK: u32 = 0x5A17C3D9;
const ACTIVATION_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

// ── SHA-256 自包含实现（零新增 crate，Cargo.lock 不变；仅用于激活码 HMAC）──
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

/// 标准 HMAC-SHA256（RFC 2104）：key 短于块长直接零填充（规范密钥 44 字节 < 64）
fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let d = sha256(key);
        k[..32].copy_from_slice(&d);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + message.len());
    for b in k.iter() {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(message);
    let inner_hash = sha256(&inner);
    let mut outer = Vec::with_capacity(64 + 32);
    for b in k.iter() {
        outer.push(b ^ 0x5c);
    }
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

/// 取字节流前 n*5 bit，按 MSB-first 流式编码为自定义 Base32 字母表的前 n 个字符
fn base32_first_n_chars(data: &[u8], n: usize) -> String {
    let mut out = String::with_capacity(n);
    let mut acc: u32 = 0;
    let mut nbits = 0;
    'outer: for byte in data {
        for i in (0..8).rev() {
            acc = (acc << 1) | (((byte >> i) & 1) as u32);
            nbits += 1;
            if nbits == 5 {
                out.push(ACTIVATION_ALPHABET[acc as usize] as char);
                acc = 0;
                nbits = 0;
                if out.len() == n {
                    break 'outer;
                }
            }
        }
    }
    out
}

/// 离线激活码验证（规范第 9 节，全流程本地完成，绝不联网）。
/// 返回状态串：valid / invalid_format / invalid_charset / invalid_signature /
///             invalid_future_code / expired
/// 永不 panic：先做 ASCII 与长度检查再切片。
#[tauri::command]
fn activation_verify(code: String) -> String {
    let c = code.trim().to_uppercase();
    if !c.is_ascii() || c.len() != 18 {
        return "invalid_format".into();
    }
    if !c.bytes().all(|b| ACTIVATION_ALPHABET.contains(&b)) {
        return "invalid_charset".into();
    }
    let time_part = &c[0..8];
    let check_part = &c[8..18];
    let digest = hmac_sha256(ACTIVATION_SECRET.as_bytes(), time_part.as_bytes());
    let expected = base32_first_n_chars(&digest, 10);
    if check_part != expected {
        return "invalid_signature".into();
    }
    // 时间部分：8 字符 × 5bit = 40bit，高 8bit 恒为 0，低 32bit 为 encodedTime
    let mut encoded: u64 = 0;
    for b in time_part.bytes() {
        let idx = ACTIVATION_ALPHABET.iter().position(|x| *x == b).unwrap_or(0) as u64;
        encoded = (encoded << 5) | idx;
    }
    let epoch_minutes = (encoded as u32) ^ ACTIVATION_TIME_MASK;
    let now_minutes = now_secs() / 60; // floor(ms/60000) 等价（非负时间）
    let age = now_minutes - epoch_minutes as i64;
    if age < 0 {
        return "invalid_future_code".into();
    }
    if age >= 1440 {
        return "expired".into();
    }
    "valid".into()
}

/// 用系统默认处理器打开外部链接（放行 http/https 与 tencent://，防注入）。
/// http/https 走系统浏览器；tencent:// 走系统协议处理器唤起本地 QQ 客户端临时会话。
/// Windows 用 rundll32 url.dll,FileProtocolHandler：GUI 子系统下不会闪控制台窗口。
#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    if !(url.starts_with("https://")
        || url.starts_with("http://")
        || url.starts_with("tencent://message/?"))
    {
        return Err("only http/https/tencent URLs are allowed".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// 关键：Tauri 对命令【返回值】不做字段名转换，serde 按字段原样输出 snake_case，
// 而前端 TS 全部按 camelCase 读取——错位会让前端拿到 undefined（如 cfg.appId），
// JSON.stringify 直接丢弃该字段 → V免签 返回「参数不完整（需要 appId, payId, type, sign）」。
// 所有返回给前端的结构体必须 rename_all = "camelCase"（新增命令同样遵守）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VmqPublicConfig {
    api_host: String,
    app_id: String,
}

// 标准 MD5（与前端 vmq.ts 的 md5 实现产出一致，V免签 服务端按此校验）
fn md5_hex(input: &str) -> String {
    let digest = md5::compute(input.as_bytes());
    digest.0.iter().map(|b| format!("{:02x}", b)).collect()
}

#[tauri::command]
fn open_devtools(window: WebviewWindow) {
    #[cfg(debug_assertions)]
    {
        window.open_devtools();
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = window;
    }
}

/// 前端首帧渲染完成 → 显示主窗口（配合 tauri.conf.json 的 visible:false，消除启动白屏）
#[tauri::command]
fn app_ready(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// 对外公开配置：不返回 appSecret，前端拿不到密钥原文
#[tauri::command]
fn vmq_public_config() -> VmqPublicConfig {
    let cfg = vmq_config();
    VmqPublicConfig { api_host: cfg.api_host, app_id: cfg.app_id }
}

/// 用 appSecret 计算签名（密钥不离开 Rust）。
/// kind=create => params=[payId, param, type, amount]，拼接 payId+param+type+amount+secret
/// kind=check|close => params=[orderId]，拼接 orderId+secret
#[tauri::command]
fn vmq_sign(kind: String, params: Vec<String>) -> String {
    let cfg = vmq_config();
    let joined = match kind.as_str() {
        "create" => {
            let pay_id = params.get(0).cloned().unwrap_or_default();
            let param = params.get(1).cloned().unwrap_or_default();
            let typ = params.get(2).cloned().unwrap_or_default();
            let amount = params.get(3).cloned().unwrap_or_default();
            format!("{pay_id}{param}{typ}{amount}{}", cfg.app_secret)
        }
        "check" | "close" => {
            let order = params.get(0).cloned().unwrap_or_default();
            format!("{order}{}", cfg.app_secret)
        }
        _ => String::new(),
    };
    md5_hex(&joined)
}

/// V免签 API 转发：由 Rust 侧用 reqwest 发出，彻底绕开 WebView/浏览器对跨域（CORS）的限制。
/// 前端只拿回原始 HTTP status + body；仅转发到 vmq_config() 配置的 api_host，不接受任意外部地址（防 SSRF）。
#[derive(Serialize)]
struct VmqProxyResp {
    status: u16,
    body: String,
}

#[tauri::command]
async fn vmq_proxy(
    path: String,
    method: Option<String>,
    headers: Option<HashMap<String, String>>,
    body: Option<String>,
) -> Result<VmqProxyResp, String> {
    let cfg = vmq_config();
    let base = if cfg.api_host.starts_with("http://") || cfg.api_host.starts_with("https://") {
        cfg.api_host.clone()
    } else {
        format!("https://{}", cfg.api_host)
    };
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    // 15s 超时：与前端浏览器分支一致，避免 V免签 服务挂起时下单/查询一直卡死
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("V免签客户端初始化失败: {e}"))?;
    let m = method.unwrap_or_else(|| "GET".into()).to_uppercase();
    let mut req = match m.as_str() {
        "POST" => client.post(&url),
        "PUT" => client.put(&url),
        "DELETE" => client.delete(&url),
        _ => client.get(&url),
    };
    if let Some(h) = headers {
        for (k, v) in h {
            req = req.header(&k, &v);
        }
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    let resp = req.send().await.map_err(|e| format!("V免签转发请求失败: {e}"))?;
    let status = resp.status().as_u16();
    let body_text = resp.text().await.map_err(|e| format!("V免签响应读取失败: {e}"))?;
    Ok(VmqProxyResp { status, body: body_text })
}

// ── 批量印记：文件扫描 / 读取 / 原子写入 ─────────────────────────────────
// 图像处理（解码/绘制/编码）全部在前端 Canvas 完成，Rust 只负责文件系统：
//   scan_images  拖入的文件/文件夹 → 图片文件清单（扩展名 + 文件头双重校验）
//   read_image   单个图片 → data URL（带 data:<mime>;base64, 前缀）
//   save_image   处理结果 → 原子写入（临时文件→校验→改名），冲突加序号，原图只读

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImageFileInfo {
    path: String,
    name: String,
    ext: String,
    size: u64,
    modified: i64,
}

/// 仅接受已知图片扩展名；GIF/TIFF 取首帧由前端 Canvas 处理。
fn image_ext_of(path: &std::path::Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif" | "tif" | "tiff" => Some(ext),
        _ => None,
    }
}

/// 读文件头判断真伪图片：拒绝改名伪装的非图片文件（低配机只读 12 字节，不解码）。
fn is_image_by_header(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut f = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut buf = [0u8; 12];
    let n = f.read(&mut buf).unwrap_or(0);
    if n < 4 {
        return false;
    }
    buf.starts_with(&[0xFF, 0xD8, 0xFF])                       // JPEG
        || buf.starts_with(&[0x89, b'P', b'N', b'G'])          // PNG
        || (buf.starts_with(b"RIFF") && n >= 12 && buf[8..12].iter().eq(b"WEBP".iter())) // WebP
        || buf.starts_with(b"BM")                              // BMP
        || buf.starts_with(b"GIF")                             // GIF
        || buf.starts_with(b"II")                              // TIFF little-endian
        || buf.starts_with(b"MM")                              // TIFF big-endian
}

fn file_modified_secs(path: &std::path::Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn push_image_info(path: &std::path::Path, out: &mut Vec<ImageFileInfo>) {
    let ext = match image_ext_of(path) {
        Some(e) => e,
        None => return,
    };
    if !is_image_by_header(path) {
        return;
    }
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    out.push(ImageFileInfo {
        path: path.to_string_lossy().to_string(),
        name,
        ext,
        size,
        modified: file_modified_secs(path),
    });
}

fn scan_image_dir(dir: &std::path::Path, recursive: bool, out: &mut Vec<ImageFileInfo>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if recursive {
                scan_image_dir(&p, true, out);
            }
        } else if p.is_file() {
            push_image_info(&p, out);
        }
    }
}

/// 拖入的路径（文件/文件夹）→ 图片清单。recursive 控制是否递归子文件夹。
#[tauri::command]
fn scan_images(paths: Vec<String>, recursive: bool) -> Result<Vec<ImageFileInfo>, String> {
    let mut out = Vec::new();
    for raw in paths {
        let path = PathBuf::from(&raw);
        if path.is_dir() {
            scan_image_dir(&path, recursive, &mut out);
        } else if path.is_file() {
            push_image_info(&path, &mut out);
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// 读取单个图片为 data URL，供前端 Canvas 解码（绝不写回原路径）。
#[tauri::command]
fn read_image(path: String) -> Result<String, String> {
    let bytes = fs::read(&path).map_err(|e| format!("读取失败: {e}"))?;
    if bytes.len() > 80 * 1024 * 1024 {
        return Err("图片过大（>80MB），已跳过".into());
    }
    let ext = image_ext_of(&PathBuf::from(&path)).unwrap_or_else(|| "png".into());
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "tif" | "tiff" => "image/tiff",
        _ => "image/png",
    };
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{b64}"))
}

/// 去掉 Windows 文件名非法字符与首尾空白/点，防止生成非法路径。
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .filter(|c| *c as u32 >= 32)
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "image".to_string()
    } else {
        cleaned
    }
}

/// 原子写入：临时文件 → 校验字节数 → 改名正式文件；输出冲突自动加序号，绝不覆盖原图。
/// 参数平铺（camelCase 由 Tauri 自动映射），与前端 saveImage({outDir,...}) 一一对应。
#[tauri::command]
fn save_image(out_dir: String, base_name: String, ext: String, data_url: String) -> Result<String, String> {
    use base64::Engine;
    let payload = data_url.split_once(',').map(|(_, p)| p).unwrap_or(&data_url);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|e| format!("图像数据解码失败: {e}"))?;
    if bytes.is_empty() {
        return Err("图像数据为空".into());
    }
    let dir = PathBuf::from(&out_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建输出目录失败: {e}"))?;
    let ext = if ext.is_empty() {
        "png".to_string()
    } else {
        ext.to_ascii_lowercase()
    };
    let base = sanitize_filename(&base_name);
    let mut final_path = dir.join(format!("{base}_印记.{ext}"));
    let mut n = 2;
    while final_path.exists() {
        final_path = dir.join(format!("{base}_印记_{n}.{ext}"));
        n += 1;
        if n > 10000 {
            return Err("同名输出文件过多".into());
        }
    }
    let tmp = dir.join(format!(".stamp_tmp_{}_{}.{}", std::process::id(), now_secs(), ext));
    fs::write(&tmp, &bytes).map_err(|e| format!("写入临时文件失败: {e}"))?;
    let written = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    if written != bytes.len() as u64 {
        let _ = fs::remove_file(&tmp);
        return Err("写入校验失败（字节数不符）".into());
    }
    if let Err(e) = fs::rename(&tmp, &final_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("改名失败: {e}"));
    }
    Ok(final_path.to_string_lossy().to_string())
}

// ── 授权凭证 ─────────────────────────────────────────────────────────────
// camelCase 输出（orderId/createdAt），alias 兼容旧 snake_case 落盘文件
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct LicenseRecord {
    #[serde(alias = "order_id")]
    order_id: String,
    machine: String,
    signature: String,
    #[serde(alias = "created_at")]
    created_at: i64,
}

#[tauri::command]
fn license_save(order_id: String, app: tauri::AppHandle) -> Result<(), String> {
    let machine = machine_id(&app);
    let signature = md5_hex(&format!("{}{}{}", order_id, machine, LICENSE_SALT));
    let record = LicenseRecord {
        order_id,
        machine,
        signature,
        created_at: now_secs(),
    };
    write_json(&data_file(&app, "license.json"), &record)
}

#[tauri::command]
fn license_load(app: tauri::AppHandle) -> Option<LicenseRecord> {
    let record: LicenseRecord = read_json(data_file(&app, "license.json"))?;
    // 校验机器绑定 + 签名：拷贝到其他机器或手工改文件都会失效
    let machine = machine_id(&app);
    if record.machine != machine {
        return None;
    }
    let expected = md5_hex(&format!("{}{}{}", record.order_id, record.machine, LICENSE_SALT));
    if record.signature != expected {
        return None;
    }
    Some(record)
}

#[tauri::command]
fn license_clear(app: tauri::AppHandle) -> Result<(), String> {
    let path = data_file(&app, "license.json");
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ── 窗口状态记忆 ─────────────────────────────────────────────────────────
#[derive(Serialize, Deserialize)]
struct WindowState {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    maximized: bool,
}

#[tauri::command]
fn window_save_state(x: i32, y: i32, w: i32, h: i32, maximized: bool, app: tauri::AppHandle) -> Result<(), String> {
    write_json(
        &data_file(&app, "window.json"),
        &WindowState { x, y, w, h, maximized },
    )
}

#[tauri::command]
fn window_load_state(app: tauri::AppHandle) -> Option<WindowState> {
    read_json(data_file(&app, "window.json"))
}

// ── 应用设置（关闭行为 + 界面语言，后者供托盘菜单使用）──────────────────
#[derive(Serialize, Deserialize, Clone)]
struct AppSettings {
    // 输出 closeBehavior 供前端 TS 读取；alias 兼容旧 settings.json 的 close_behavior
    #[serde(default, rename = "closeBehavior", alias = "close_behavior")]
    close_behavior: String, // "tray" | "quit"
    #[serde(default = "default_locale")]
    locale: String, // "zh-CN" | "en-US"，由前端 set_app_locale 同步
}
impl Default for AppSettings {
    fn default() -> Self {
        Self { close_behavior: String::new(), locale: default_locale() }
    }
}
fn default_locale() -> String {
    "zh-CN".into()
}

#[tauri::command]
fn settings_save(close_behavior: String, app: tauri::AppHandle) -> Result<(), String> {
    // 只更新 close_behavior，保留 locale（旧设置文件向后兼容）
    let mut s: AppSettings = read_json(data_file(&app, "settings.json")).unwrap_or_default();
    s.close_behavior = close_behavior;
    write_json(&data_file(&app, "settings.json"), &s)
}

#[tauri::command]
fn settings_load(app: tauri::AppHandle) -> AppSettings {
    read_json(data_file(&app, "settings.json")).unwrap_or_default()
}

/// 前端切换界面语言时调用：写入设置并即时重建托盘菜单（托盘文案不硬编码，跟随 locale）
#[tauri::command]
fn set_app_locale(locale: String, app: tauri::AppHandle) -> Result<(), String> {
    if locale != "zh-CN" && locale != "en-US" {
        return Err(format!("unsupported locale: {locale}"));
    }
    let mut s: AppSettings = read_json(data_file(&app, "settings.json")).unwrap_or_default();
    s.locale = locale;
    write_json(&data_file(&app, "settings.json"), &s)?;
    let state = app.state::<AppState>();
    if let Some(tray) = &state.tray {
        let menu = tray_menu_for(&app, &s.locale).map_err(|e| e.to_string())?;
        tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ── 工具函数 ─────────────────────────────────────────────────────────────
fn data_file(app: &tauri::AppHandle, name: &str) -> PathBuf {
    match app.path().app_data_dir() {
        Ok(dir) => dir.join(name),
        Err(_) => PathBuf::from(name),
    }
}

fn write_json<T: Serialize>(path: &std::path::Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let s = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, s).map_err(|e| e.to_string())
}

fn read_json<T: for<'de> Deserialize<'de>>(path: PathBuf) -> Option<T> {
    let s = fs::read_to_string(path).ok()?;
    serde_json::from_str(&s).ok()
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 稳定的「机器码」：首次运行随机生成并落盘，之后读缓存；用于把授权绑到本机
fn machine_id(app: &tauri::AppHandle) -> String {
    let path = data_file(app, "machine.json");
    if let Some(id) = read_json::<String>(path.clone()) {
        return id;
    }
    let id = uuid::Uuid::new_v4().to_string();
    let _ = write_json(&path, &id);
    id
}

fn save_window_state(window: &tauri::Window) {
    let app = window.app_handle();
    let pos = window.outer_position().unwrap_or_default();
    let size = window.outer_size().unwrap_or_default();
    let state = WindowState {
        x: pos.x,
        y: pos.y,
        w: size.width as i32,
        h: size.height as i32,
        maximized: window.is_maximized().unwrap_or(false),
    };
    let _ = write_json(&data_file(&app, "window.json"), &state);
}

// ── 托盘 ─────────────────────────────────────────────────────────────────
// 托盘菜单文案跟随 locale（settings.json，由前端 set_app_locale 同步），
// 切换语言即时重建菜单；新增 Rust 侧 UI 文案必须同样 locale 化，禁止硬编码。

/// 托盘句柄托管：语言切换时重建托盘菜单用
struct AppState {
    tray: Option<TrayIcon>,
}

fn tray_menu_for(app: &tauri::AppHandle, locale: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let zh = locale != "en-US";
    let (show_text, quit_text) = if zh { ("显示主窗口", "退出") } else { ("Show Main Window", "Exit") };
    let show = MenuItem::with_id(app, "show", show_text, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit_text, true, None::<&str>)?;
    Menu::with_items(app, &[&show, &quit])
}

fn current_locale(app: &tauri::AppHandle) -> String {
    read_json::<AppSettings>(data_file(app, "settings.json"))
        .map(|s| s.locale)
        .unwrap_or_else(default_locale)
}

fn build_tray(app: &tauri::AppHandle) -> tauri::Result<TrayIcon> {
    let menu = tray_menu_for(app, &current_locale(app))?;
    let icon = app
        .default_window_icon()
        .cloned()
        .expect("缺少默认窗口图标（请在 tauri.conf.json 的 bundle.icon 配置）");
    let tray = TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(tray)
}

pub fn run() {
    tauri::Builder::default()
        // 单实例：二次启动不新开窗口，唤起已有主窗口（避免多开并发写坏状态文件）
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .setup(|app| {
            // 1) 启动恢复窗口位置/尺寸（Tauri 2 用 maximize()/unmaximize()，无 set_maximized）
            if let Some(win) = app.get_webview_window("main") {
                if let Some(st) = read_json::<WindowState>(data_file(&app.app_handle(), "window.json")) {
                    if st.maximized {
                        let _ = win.maximize();
                    } else {
                        let _ = win.unmaximize();
                        let _ = win.set_position(tauri::LogicalPosition::new(st.x, st.y));
                        let _ = win.set_size(tauri::LogicalSize::new(st.w, st.h));
                    }
                }
            }
            // 2) 系统托盘（文案跟随 locale）+ 句柄托管供语言切换时重建菜单
            let tray = build_tray(app.handle())?;
            app.manage(AppState { tray: Some(tray) });
            // 3) 显示兜底：5 秒内未收到前端 app_ready 也强制显示窗口
            //    （防止前端异常时窗口永远隐藏；正常路径由前端首帧后立即显示）
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(5));
                if let Some(w) = handle.get_webview_window("main") {
                    if !w.is_visible().unwrap_or(true) {
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_devtools,
            app_ready,
            vmq_public_config,
            vmq_sign,
            vmq_proxy,
            license_save,
            license_load,
            license_clear,
            window_save_state,
            window_load_state,
            settings_save,
            settings_load,
            set_app_locale,
            activation_verify,
            open_external,
            scan_images,
            read_image,
            save_image
        ])
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                // 移动 / 缩放：实时保存窗口状态（夹回屏幕内的逻辑交给恢复时处理）
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    save_window_state(window);
                }
                // 关闭：先保存最终位置，再按「关闭行为」决定退出还是最小化到托盘
                WindowEvent::CloseRequested { api, .. } => {
                    save_window_state(window);
                    let settings: AppSettings =
                        read_json(data_file(&window.app_handle(), "settings.json")).unwrap_or_default();
                    if settings.close_behavior == "tray" {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("启动 Tauri 应用失败");
}
