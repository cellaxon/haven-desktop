//! Windows 실행 파일에 아이콘과 버전 정보를 넣는다.
//!
//! - 아이콘은 리소스 ID 1이어야 한다. GPUI가 창 아이콘을 ID 1에서 읽고, 탐색기도 가장 낮은
//!   ID의 아이콘을 쓴다.
//! - 매니페스트(DPI 인식, 공용 컨트롤 6)는 GPUI의 `windows-manifest` 기능이 이미 넣으므로
//!   여기서 또 넣으면 링크가 중복 리소스로 실패한다.
//! - 버전은 `Cargo.toml`의 버전을 그대로 쓴다.

use std::env;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

/// 실패하면 cargo가 빌드를 멈추고 이 오류를 보인다.
fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=resources/app.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let icon = manifest_dir.join("resources").join("app.ico");
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let rc = out_dir.join("app.rc");
    fs::write(&rc, resource_script(&icon.display().to_string())?)
        .map_err(|e| format!("{}: {e}", rc.display()))?;
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .map_err(|e| format!("embedding the icon and version resource failed: {e}"))?;
    Ok(())
}

fn number(name: &str) -> Result<u16, Box<dyn Error>> {
    let value = env::var(name)?;
    Ok(value.parse().map_err(|e| format!("{name}={value}: {e}"))?)
}

fn resource_script(icon: &str) -> Result<String, Box<dyn Error>> {
    let (major, minor, patch) = (
        number("CARGO_PKG_VERSION_MAJOR")?,
        number("CARGO_PKG_VERSION_MINOR")?,
        number("CARGO_PKG_VERSION_PATCH")?,
    );
    let version = env::var("CARGO_PKG_VERSION")?;
    // rc 문자열 안에서는 \가 이스케이프 문자다.
    let icon = icon.replace('\\', "\\\\");
    Ok(format!(
        r#"#include <winver.h>

1 ICON "{icon}"

VS_VERSION_INFO VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK VS_FFI_FILEFLAGSMASK
FILEFLAGS 0
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
FILESUBTYPE VFT2_UNKNOWN
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "CELLAXON Inc."
            VALUE "FileDescription", "CELLAXON Haven Desktop"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "haven-desktop"
            VALUE "LegalCopyright", "Copyright (c) 2026 CELLAXON Inc. MIT License."
            VALUE "OriginalFilename", "haven-desktop.exe"
            VALUE "ProductName", "CELLAXON Haven Desktop"
            VALUE "ProductVersion", "{version}"
            VALUE "Comments", "Unofficial desktop app for the wslc CLI. Not affiliated with Microsoft."
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    ))
}
