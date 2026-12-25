//! Windows 파일 선택·저장 창.
//!
//! 자동 점검 모드(`automation` 기능, `--automation`)에서는 실제 창을 띄우지 않는다. 점검기가 화면
//! 밖 창을 조작할 수 없어 앱이 멈춘 것처럼 보이기 때문이다. 대신 `file_dialog` 명령으로 미리 넣어 둔
//! 답을 쓰고, 답이 없으면 취소로 본다.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use gpui_kit::{App, PathPromptOptions};

/// 고른 경로. 취소했거나 창을 띄우지 못했으면 `None`.
pub type Picked<T> = Pin<Box<dyn Future<Output = Option<T>>>>;

/// 기존 파일·폴더를 고르게 한다.
pub fn paths(cx: &App, options: PathPromptOptions) -> Picked<Vec<PathBuf>> {
    #[cfg(feature = "automation")]
    if crate::automation::requested() {
        let what = options
            .prompt
            .as_ref()
            .map(|p| p.to_string())
            .unwrap_or_default();
        let answer = crate::automation::take_file_answer(&format!("open: {what}"));
        return Box::pin(async move { answer.filter(|p| !p.is_empty()) });
    }
    let rx = cx.prompt_for_paths(options);
    Box::pin(async move { rx.await.ok().and_then(Result::ok).flatten() })
}

/// 저장할 새 경로를 묻는다.
pub fn new_path(cx: &App, directory: &Path, suggested: Option<&str>) -> Picked<PathBuf> {
    #[cfg(feature = "automation")]
    if crate::automation::requested() {
        let answer = crate::automation::take_file_answer(&format!(
            "save: {}",
            suggested.unwrap_or_default()
        ));
        return Box::pin(async move { answer.and_then(|p| p.into_iter().next()) });
    }
    let rx = cx.prompt_for_new_path(directory, suggested);
    Box::pin(async move { rx.await.ok().and_then(Result::ok).flatten() })
}
