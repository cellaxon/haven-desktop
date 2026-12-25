# 색 테마 출처

테마 메뉴(사이드바 맨 아래, 설정 → 일반)의 기본 라이트·기본 다크 말고 나머지 테마는 아래 MIT
오픈소스 VS Code 테마의 색을 옮긴 것입니다. 색 값만 가져왔고 글꼴·아이콘·로고는 쓰지 않습니다.
코드의 상수는 `crates/haven-desktop/src/style.rs`에 있습니다. 테마 이름은 출처를 밝히려고 쓴 것이며,
해당 프로젝트·회사와 관계가 있다는 뜻이 아닙니다.

| 앱의 테마 | 출처 | 라이선스 |
|---|---|---|
| GitHub Light, GitHub Dark | [primer/github-vscode-theme](https://github.com/primer/github-vscode-theme) 6.3.5 (Light Default, Dark Default), [@primer/primitives](https://github.com/primer/primitives) 7.10.0 | MIT (`LICENSE-github-vscode-theme.txt`, `LICENSE-primer-primitives.txt`) |
| Solarized Light, Solarized Dark | [microsoft/vscode](https://github.com/microsoft/vscode) 내장 테마 | MIT (`LICENSE-solarized-vscode.txt`) |
| Catppuccin Latte, Catppuccin Mocha | [catppuccin/palette](https://github.com/catppuccin/palette) | MIT (`LICENSE-catppuccin.txt`) |
| Ayu Light | [ayu-theme/vscode-ayu](https://github.com/ayu-theme/vscode-ayu) (Light; Dark는 Ayu Light의 터미널 색으로만 씀) | MIT (`LICENSE-ayu.txt`) |
| One Dark Pro | [Binaryify/OneDark-Pro](https://github.com/Binaryify/OneDark-Pro) | MIT (`LICENSE-one-dark-pro.txt`) |
| Dracula | [dracula/visual-studio-code](https://github.com/dracula/visual-studio-code) | MIT (`LICENSE-dracula.txt`) |
| Nord | [nordtheme/visual-studio-code](https://github.com/nordtheme/visual-studio-code) | MIT (`LICENSE-nord.txt`) |
| Tokyo Night | [enkia/tokyo-night-vscode-theme](https://github.com/enkia/tokyo-night-vscode-theme) (Tokyo Night) | MIT (`LICENSE-tokyo-night.txt`) |
| Night Owl | [sdras/night-owl-vscode-theme](https://github.com/sdras/night-owl-vscode-theme) | MIT (`LICENSE-night-owl.txt`) |
| Gruvbox Dark | [jdinhify/vscode-theme-gruvbox](https://github.com/jdinhify/vscode-theme-gruvbox) (Dark Medium) | MIT (`LICENSE-gruvbox.txt`) |

## 고친 점

- 반투명 색(`#rrggbbaa`)은 그 테마의 바탕에 섞은 불투명 색으로 바꿨습니다.
- 원본에 없는 색(버튼을 올렸을 때·눌렀을 때, 옅은 빨강 바탕)은 같은 색의 명도를 옮기거나 바탕에
  섞어 만들었습니다.
- 글자·상태 색이 바탕과 4.5:1(WCAG AA)이 안 되면 명도만 옮겨 맞췄습니다. `style.rs`의 테스트
  (`every_color_theme_keeps_text_readable`)가 모든 테마를 검사합니다. 옮긴 색:
  - GitHub Light: error `#cf222e`→`#b71c28` / Dark: error `#f85149`→`#f8564e`
  - Solarized Light: 흐린 글자 `#586e75`→`#566c73`, 실행 `#859900`→`#636e00`, 작업 중 `#b58900`→`#826300`,
    error `#dc322f`→`#bd2421`, 정보 `#268bd2`→`#1f6da4` / Dark: error `#dc322f`→`#f28380`,
    정보 `#268bd2`→`#57aae3`
  - Catppuccin Latte: 흐린 글자 `#6c6f85`→`#646779`, 실행 `#40a02b`→`#2d7821`, 작업 중 `#fe640b`→`#b84201`,
    error `#d20f39`→`#af0f32`, 주 색 `#1e66f5`→`#0a5af5` / Mocha: 없음
  - Ayu Light: 흐린 글자 `#8490a0`→`#677286`, 실행 `#6cbf43`→`#497d30`, 작업 중 `#eba400`→`#966700`,
    error `#e65050`→`#c31e1e`, 주 색 `#f29718`→`#a3630d`, 정보 `#22a4e6`→`#1279a2`, 주 버튼 글자
    `#7e4b01`→`#fef7ee`
  - One Dark Pro: error `#e06c75`→`#e07a83`
  - Dracula: error `#ff5555`→`#ff6d6d`
  - Nord: 실행 `#a3be8c`→`#a4bf8e`, error `#bf616a`→`#e9a4ac`
  - Tokyo Night: 흐린 글자 `#787c99`→`#7e829d`, error `#f7768e`→`#f77b92`
  - Night Owl, Gruvbox Dark: error만 각각 `#ef5350`→`#ef6461`, `#fb4934`→`#fb6955`
- 터미널은 라이트 테마에서도 어두운 화면이라, 라이트 테마는 같은 묶음의 다크 쪽 글자색과
  16색(`terminal.ansi*`)을 씁니다.
