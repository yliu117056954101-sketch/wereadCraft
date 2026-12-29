//! 构建脚本：给 Windows 可执行文件嵌入 PE 版本资源。
//!
//! 作用：让「文件属性 → 详细信息」里有内容——公司（CompanyName）、产品名称（ProductName）、
//! 文件说明（FileDescription）、文件版本 / 产品版本、版权、原始文件名。
//! 做法：生成 UTF-8 的 `version.rc` → 调 Windows SDK 的 `rc.exe` 编译成 `.res` →
//! 用 `cargo:rustc-link-arg-bins` 把 `.res` 交给链接器嵌入。
//! 找不到 `rc.exe` 或编译失败时只打 `cargo:warning`，不影响程序构建（只是没有元数据）。
//!
//! 注意：这里的「公司/产品」不是 Windows 的「发布者」——「发布者」来自 Authenticode
//! 数字签名证书的 Subject，必须另外用代码签名证书给 exe 签名（见专家包 conventions）。

use std::path::PathBuf;
use std::process::Command;

/// 查找 Windows SDK 的 `rc.exe`：先看 PATH，再在 Windows Kits 10 里取版本号最大的 x64 版。
fn find_rc() -> Option<PathBuf> {
    if let Ok(out) = Command::new("where").arg("rc.exe").output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = PathBuf::from(line.trim());
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    let roots = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    let mut best: Option<(u64, PathBuf)> = None;
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path().join("x64").join("rc.exe");
            if p.is_file() {
                let key: u64 = entry
                    .file_name()
                    .to_string_lossy()
                    .chars()
                    .filter(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0);
                if best.as_ref().map(|(k, _)| key > *k).unwrap_or(true) {
                    best = Some((key, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let parts: Vec<String> = version
        .split('.')
        .map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .collect();
    let part = |i: usize| parts.get(i).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| "0".into());
    let quad = format!("{},{},{},0", part(0), part(1), part(2));
    let dotted = format!("{}.{}.{}.0", part(0), part(1), part(2));

    // 应用图标：把 assets/icon.ico 复制到 OUT_DIR，rc 里用相对文件名引用（1 ICON = 资源 ID 1，最小图标 ID）
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let icon_src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut icon_rc = String::new();
    if icon_src.is_file() {
        let icon_dst = out_dir.join("icon.ico");
        if let Err(e) = std::fs::copy(&icon_src, &icon_dst) {
            println!("cargo:warning=复制 icon.ico 失败: {e}");
        } else {
            icon_rc = "1 ICON \"icon.ico\"\r\n".to_string();
        }
    } else {
        println!("cargo:warning=缺少 assets/icon.ico，跳过图标资源嵌入");
    }

    // 语言 0x0804（简体中文）+ 代码页 1200（Unicode），与 VarFileInfo.Translation 对应
    let rc_text = format!(
        "#pragma code_page(65001)\r\n\
{icon_rc}\
1 VERSIONINFO\r\n\
FILEVERSION {quad}\r\n\
PRODUCTVERSION {quad}\r\n\
FILEFLAGSMASK 0x3fL\r\n\
FILEFLAGS 0x0L\r\n\
FILEOS 0x40004L\r\n\
FILETYPE 0x1L\r\n\
FILESUBTYPE 0x0L\r\n\
BEGIN\r\n\
  BLOCK \"StringFileInfo\"\r\n\
  BEGIN\r\n\
    BLOCK \"080404b0\"\r\n\
    BEGIN\r\n\
      VALUE \"CompanyName\", \"LIUYANG\"\r\n\
      VALUE \"FileDescription\", \"wereadCraft · 微信读书桌面客户端（原生 Rust）\"\r\n\
      VALUE \"FileVersion\", \"{dotted}\"\r\n\
      VALUE \"InternalName\", \"wereadCraft\"\r\n\
      VALUE \"LegalCopyright\", \"Copyright © 2026 LIUYANG\"\r\n\
      VALUE \"OriginalFilename\", \"wereadCraft.exe\"\r\n\
      VALUE \"ProductName\", \"wereadCraft\"\r\n\
      VALUE \"ProductVersion\", \"{dotted}\"\r\n\
    END\r\n\
  END\r\n\
  BLOCK \"VarFileInfo\"\r\n\
  BEGIN\r\n\
    VALUE \"Translation\", 0x0804, 1200\r\n\
  END\r\n\
END\r\n"
    );

    let rc_path = out_dir.join("version.rc");
    let res_path = out_dir.join("version.res");
    if let Err(e) = std::fs::write(&rc_path, rc_text.as_bytes()) {
        println!("cargo:warning=写入 version.rc 失败: {e}");
        return;
    }

    let Some(rc) = find_rc() else {
        println!("cargo:warning=未找到 rc.exe（Windows SDK），跳过版本资源嵌入");
        return;
    };
    let _ = std::fs::remove_file(&res_path);
    match Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .current_dir(&out_dir)
        .output()
    {
        Ok(o) if o.status.success() && res_path.is_file() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(o) => println!(
            "cargo:warning=rc.exe 编译版本资源失败: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ),
        Err(e) => println!("cargo:warning=调用 rc.exe 失败: {e}"),
    }
}
