//! クリップボードに文字を入れる（OS の道具を呼ぶ。Windows は PowerShell の Set-Clipboard、mac は pbcopy、ほかは wl-copy / xclip）。

use std::io::Write;
use std::process::{Command, Stdio};

fn pipe(mut cmd: Command, text: &str) -> Result<(), String> {
    let mut ch = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    ch.stdin.take().ok_or("標準入力がありません")?.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    let st = ch.wait().map_err(|e| e.to_string())?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("終了コード {st}"))
    }
}

/// text をクリップボードに入れる
pub fn copy(text: &str) -> Result<(), String> {
    if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command",
                "[Console]::InputEncoding=[Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // 窓を出さない
        }
        return pipe(c, text);
    }
    if cfg!(target_os = "macos") {
        return pipe(Command::new("pbcopy"), text);
    }
    let mut w = Command::new("wl-copy");
    w.arg("--type").arg("text/plain");
    pipe(w, text).or_else(|_| {
        let mut x = Command::new("xclip");
        x.args(["-selection", "clipboard"]);
        pipe(x, text)
    })
}
