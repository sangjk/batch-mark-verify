// 防止控制台窗口在 Windows release 下弹出
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// WebView2 用户数据目录兜底（**防御性措施，不是 10.1.2.10 的首因**）。
///
/// 适用场景：若 WebView2 的用户数据目录（缓存 / Cookie / LocalStorage）落在不可写位置
/// （MSIX 安装目录 `C:\Program Files\WindowsApps\...` 不可写），webview 创建会失败、
/// 进程在窗口出现前退出——本地路径可写，所以这种情况永远无法本地复现。
///
/// 说明：Tauri 2 通常已显式把 dataDirectory 指向 `%LOCALAPPDATA%\<identifier>\EBWebView`，
/// 正常环境下本函数是**空操作**；保留它是为受限/异常环境兜底。
///
/// ⚠️ 排查商店认证「启动即崩溃（Error Message: N/A）」时，**先查 MSIX 清单的
/// Application@EntryPoint 是否为 Windows.FullTrustApplication**（AGENT.md 踩坑清单 #18，
/// 那才是首要根因）；不要只盯这里，也不要以为改了这里就万事大吉。
fn init_webview_environment() {
    #[cfg(windows)]
    {
        use std::path::PathBuf;
        let mut chosen: Option<PathBuf> = None;
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let dir = PathBuf::from(local).join("EBWebView");
            if std::fs::create_dir_all(&dir).is_ok() {
                chosen = Some(dir);
            }
        }
        if chosen.is_none() {
            let dir = std::env::temp_dir().join("EBWebView"); // 兜底
            if std::fs::create_dir_all(&dir).is_ok() {
                chosen = Some(dir);
            }
        }
        if let Some(dir) = &chosen {
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir.as_os_str());
        }
        // 无人值守（认证）环境：关闭首次运行欢迎页；追加而非覆盖已有值
        let existing =
            std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").unwrap_or_default();
        if !existing.contains("--no-first-run") {
            std::env::set_var(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                if existing.trim().is_empty() {
                    "--no-first-run".into()
                } else {
                    format!("{existing} --no-first-run")
                },
            );
        }
    }
}

fn main() {
    init_webview_environment(); // 必须是第一行逻辑：先于任何 WebView2 初始化
    base_window_lib::run()
}
