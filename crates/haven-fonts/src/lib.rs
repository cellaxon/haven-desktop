//! 앱에 넣는 글꼴. 큰 파일을 `include_bytes!`로 앱 crate에 넣으면 앱을 고칠 때마다 다시 넣느라
//! 빌드가 몇 분씩 늘어나므로, 바뀌지 않는 이 작은 crate에 둔다.
//!
//! 출처·해시·라이선스는 assets/fonts/README.md.

/// D2Coding 1.3.2 보통체(NAVER, SIL Open Font License 1.1). 고치지 않은 원본 파일.
pub static D2CODING_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/D2Coding-Regular.ttf");

/// D2Coding의 라이선스(SIL OFL 1.1). 고지 파일이 없는 소스 빌드도 보일 수 있게 넣는다.
pub static D2CODING_LICENSE: &str = include_str!("../../../assets/fonts/D2Coding-OFL.txt");

#[cfg(test)]
mod tests {
    /// 저장소의 글꼴이 기록한 원본 그대로인지(Git LFS 포인터나 다른 파일로 바뀌지 않았는지).
    /// SHA-256은 assets/fonts/README.md에 있다. 여기서는 크기와 TrueType 머리만 본다.
    #[test]
    fn the_bundled_font_is_the_recorded_file() {
        assert_eq!(super::D2CODING_REGULAR.len(), 4_185_844);
        assert_eq!(&super::D2CODING_REGULAR[..4], &[0, 1, 0, 0]);
    }
}
