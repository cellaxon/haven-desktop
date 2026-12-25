//! 목록에서 여러 항목 고르기: 누르면 하나만, Ctrl은 더하기·빼기, Shift는 기준 행부터 범위.
//!
//! 이름으로 기억한다. 목록을 새로 읽어도 같은 이름이면 고른 채로 남길 수 있다.
//! 키보드: 위·아래·Home·End·PageUp·PageDown으로 옮기고(Shift면 범위), Ctrl+A로 모두 고른다.

use std::collections::{BTreeSet, HashSet};

/// 누를 때 함께 누른 키: `toggle`은 Ctrl(더하기·빼기), `range`는 Shift(범위).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Pick {
    pub toggle: bool,
    pub range: bool,
}

impl Pick {
    /// 누른 때의 키 상태로(Windows에서 Ctrl).
    pub fn from_modifiers(modifiers: &gpui_kit::Modifiers, cx: &gpui_kit::App) -> Self {
        Self {
            toggle: modifiers.secondary(cx),
            range: modifiers.shift,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Selection {
    names: BTreeSet<String>,
    /// Shift 범위의 기준 행(마지막으로 그냥 누르거나 Ctrl로 누른 행).
    anchor: Option<usize>,
    /// 키보드로 옮길 때의 지금 행(마지막으로 누르거나 옮겨 간 행). Enter가 이 행을 연다.
    cursor: Option<usize>,
    /// 지금 행과 기준 행의 이름. 같은 폴더를 다시 읽으면(F5, 전송이 끝난 뒤) 행 번호를 이름으로
    /// 다시 찾아 Shift 범위와 화살표가 이어지게 한다.
    cursor_name: Option<String>,
    anchor_name: Option<String>,
}

/// 목록에서 누른 키가 뜻하는 일. 고르기는 `Selection::key`가 이미 했다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ListKey {
    /// 고른 것이 바뀌었다. 이 행이 보이게 스크롤한다.
    Moved(usize),
    /// 모두 골랐다.
    All,
    /// Enter: 지금 행을 연다.
    Open(usize),
    /// Backspace·Alt+위: 위 폴더로.
    Up,
    /// F5: 새로 고침.
    Refresh,
}

/// PageUp·PageDown이 옮기는 행 수.
const PAGE: usize = 10;

impl Selection {
    pub fn clear(&mut self) {
        self.names.clear();
        self.forget_rows();
    }

    fn forget_rows(&mut self) {
        self.anchor = None;
        self.cursor = None;
        self.anchor_name = None;
        self.cursor_name = None;
    }

    /// 키보드로 옮길 때의 지금 행.
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// 고른 이름들(목록 순서가 아니라 이름 순).
    #[cfg(test)]
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.names.iter()
    }

    /// `names[ix]` 행을 눌렀다.
    pub fn click(&mut self, ix: usize, names: &[&str], how: Pick) {
        let Some(name) = names.get(ix) else {
            return;
        };
        self.cursor = Some(ix);
        if how.range {
            let anchor = self.anchor.filter(|a| *a < names.len()).unwrap_or(ix);
            let (from, to) = (anchor.min(ix), anchor.max(ix));
            if !how.toggle {
                self.names.clear();
            }
            self.names
                .extend(names[from..=to].iter().map(|n| n.to_string()));
            // 기준은 그대로 두어 Shift로 범위를 다시 고를 수 있게 한다.
            self.anchor = Some(anchor);
        } else if how.toggle {
            if !self.names.remove(*name) {
                self.names.insert(name.to_string());
            }
            self.anchor = Some(ix);
        } else {
            self.names.clear();
            self.names.insert(name.to_string());
            self.anchor = Some(ix);
        }
        self.cursor_name = Some(name.to_string());
        self.anchor_name = self
            .anchor
            .and_then(|a| names.get(a))
            .map(|n| n.to_string());
    }

    pub fn select_all(&mut self, names: &[&str]) {
        self.names = names.iter().map(|n| n.to_string()).collect();
    }

    /// 목록에 초점이 있을 때 누른 키를 처리한다. 목록이 다룰 키가 아니면 `None`.
    /// `names`는 지금 목록의 이름(행 순서).
    pub fn key(&mut self, keystroke: &gpui_kit::Keystroke, names: &[&str]) -> Option<ListKey> {
        let m = &keystroke.modifiers;
        let plain = !m.control && !m.alt && !m.platform;
        let last = names.len().checked_sub(1);
        // 지금 행이 없으면 아래쪽 키는 첫 행, 위쪽 키는 마지막 행에서 시작한다.
        let step = |down: bool, by: usize| -> Option<usize> {
            let last = last?;
            Some(match self.cursor.filter(|c| *c <= last) {
                None if down => 0,
                None => last,
                Some(c) if down => (c + by).min(last),
                Some(c) => c.saturating_sub(by),
            })
        };
        let to = match keystroke.key.as_str() {
            "up" if m.alt && !m.control => return Some(ListKey::Up),
            "backspace" if plain && !m.shift => return Some(ListKey::Up),
            "f5" if plain => return Some(ListKey::Refresh),
            "a" if m.control && !m.alt && !m.shift => {
                self.select_all(names);
                return Some(ListKey::All);
            }
            "enter" if plain && !m.shift => {
                return self
                    .cursor
                    .filter(|c| last.is_some_and(|l| *c <= l))
                    .map(ListKey::Open)
            }
            "up" if plain => step(false, 1),
            "down" if plain => step(true, 1),
            "pageup" if plain => step(false, PAGE),
            "pagedown" if plain => step(true, PAGE),
            "home" if plain => last.map(|_| 0),
            "end" if plain => last,
            _ => return None,
        };
        let to = to?;
        let how = Pick {
            toggle: false,
            range: m.shift,
        };
        self.click(to, names, how);
        Some(ListKey::Moved(to))
    }

    /// 이 이름들만 고른다(다시 하기에서 미리 골라 둘 때). 목록에 없는 이름은 `retain`이 뺀다.
    pub fn set(&mut self, names: impl IntoIterator<Item = String>) {
        self.names = names.into_iter().collect();
        self.forget_rows();
    }

    /// 새 목록에 없는 이름은 뺀다. 행 번호가 바뀌었을 수 있어 지금 행과 기준 행은 이름으로 다시
    /// 찾는다. 그 이름이 없거나 `set` 뒤라 모르면 고른 것 중 첫 행으로(위 폴더로 가며 골라 둔
    /// 폴더에서 키보드로 이어 간다), 고른 것도 없으면 비운다.
    pub fn retain(&mut self, names: &[&str]) {
        // 큰 폴더(만 개 넘게)에서 모두 고른 뒤 다시 읽어도 느려지지 않게.
        let listed: HashSet<&str> = names.iter().copied().collect();
        self.names.retain(|n| listed.contains(n.as_str()));
        let find = |name: &Option<String>| {
            let name = name.as_deref()?;
            names.iter().position(|n| *n == name)
        };
        let first = names.iter().position(|n| self.names.contains(*n));
        self.cursor = find(&self.cursor_name).or(first);
        self.anchor = find(&self.anchor_name).or(self.cursor);
        let name_at = |ix: Option<usize>| ix.and_then(|i| names.get(i)).map(|n| n.to_string());
        self.cursor_name = name_at(self.cursor);
        self.anchor_name = name_at(self.anchor);
    }
}

/// 다른 폴더를 읽은 뒤의 스크롤: 지금 행(골라 둔 것)이 있으면 그 행을 가운데로, 없으면 맨 위로.
pub fn scroll_after_load(scroll: &gpui_kit::UniformListScrollHandle, selection: &Selection) {
    use gpui_kit::ScrollStrategy;
    match selection.cursor() {
        Some(row) => scroll.scroll_to_item(row, ScrollStrategy::Center),
        None => scroll.scroll_to_item(0, ScrollStrategy::Top),
    }
}

/// 어느 폴더를 읽으면 고를 이름들(다시 하기). 그 폴더 목록이 오기 전에 다른 폴더로 옮겨 가면
/// 버린다. 같은 이름(`src`, `README.md`)이 엉뚱한 폴더에서 골라지지 않게 폴더를 함께 기억한다.
#[derive(Debug)]
pub struct Pending<K>(Option<(K, Vec<String>)>);

impl<K> Default for Pending<K> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: PartialEq> Pending<K> {
    pub fn set(&mut self, at: K, names: Vec<String>) {
        self.0 = Some((at, names));
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// `at` 폴더 목록을 읽었다. 그 폴더 몫이면 `selection`을 그 이름들로 바꾼다. 어느 쪽이든 비운다.
    pub fn apply(&mut self, at: &K, selection: &mut Selection) {
        match self.0.take() {
            Some((k, names)) if &k == at => selection.set(names),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 5] = ["a", "b", "c", "d", "e"];

    fn ctrl() -> Pick {
        Pick {
            toggle: true,
            range: false,
        }
    }
    fn shift() -> Pick {
        Pick {
            toggle: false,
            range: true,
        }
    }
    fn picked(s: &Selection) -> Vec<&str> {
        s.names().map(String::as_str).collect()
    }

    #[test]
    fn plain_click_picks_one() {
        let mut s = Selection::default();
        s.click(1, &NAMES, Pick::default());
        s.click(3, &NAMES, Pick::default());
        assert_eq!(picked(&s), ["d"]);
    }

    #[test]
    fn ctrl_toggles() {
        let mut s = Selection::default();
        s.click(0, &NAMES, Pick::default());
        s.click(2, &NAMES, ctrl());
        s.click(4, &NAMES, ctrl());
        s.click(0, &NAMES, ctrl());
        assert_eq!(picked(&s), ["c", "e"]);
    }

    #[test]
    fn shift_picks_a_range_from_the_anchor() {
        let mut s = Selection::default();
        s.click(3, &NAMES, Pick::default());
        s.click(1, &NAMES, shift());
        assert_eq!(picked(&s), ["b", "c", "d"]);
        // 같은 기준에서 범위를 다시 고르면 바꾼다.
        s.click(4, &NAMES, shift());
        assert_eq!(picked(&s), ["d", "e"]);
    }

    #[test]
    fn shift_without_anchor_picks_one() {
        let mut s = Selection::default();
        s.click(2, &NAMES, shift());
        assert_eq!(picked(&s), ["c"]);
    }

    #[test]
    fn pending_names_apply_only_to_their_folder() {
        let mut s = Selection::default();
        let mut p = Pending::default();
        p.set("/a", vec!["x".into()]);
        p.apply(&"/b", &mut s);
        assert!(picked(&s).is_empty());
        // 한 번 다른 폴더를 읽으면 버린다.
        p.apply(&"/a", &mut s);
        assert!(picked(&s).is_empty());
        p.set("/a", vec!["x".into()]);
        p.apply(&"/a", &mut s);
        assert_eq!(picked(&s), ["x"]);
    }

    fn press(s: &mut Selection, key: &'static str) -> Option<ListKey> {
        s.key(&gpui_kit::Keystroke::parse(key).unwrap(), &NAMES)
    }

    #[test]
    fn arrow_keys_move_and_shift_extends() {
        let mut s = Selection::default();
        assert_eq!(press(&mut s, "down"), Some(ListKey::Moved(0)));
        assert_eq!(press(&mut s, "down"), Some(ListKey::Moved(1)));
        assert_eq!(picked(&s), ["b"]);
        assert_eq!(press(&mut s, "shift-down"), Some(ListKey::Moved(2)));
        assert_eq!(press(&mut s, "shift-down"), Some(ListKey::Moved(3)));
        assert_eq!(picked(&s), ["b", "c", "d"]);
        assert_eq!(press(&mut s, "end"), Some(ListKey::Moved(4)));
        assert_eq!(picked(&s), ["e"]);
        // 끝에서 더 내려가도 그대로.
        assert_eq!(press(&mut s, "pagedown"), Some(ListKey::Moved(4)));
        assert_eq!(press(&mut s, "shift-home"), Some(ListKey::Moved(0)));
        assert_eq!(picked(&s), NAMES);
        assert_eq!(press(&mut s, "enter"), Some(ListKey::Open(0)));
    }

    #[test]
    fn other_keys() {
        let mut s = Selection::default();
        // 지금 행이 없으면 위쪽 키는 마지막 행부터, Enter는 할 일이 없다.
        assert_eq!(press(&mut s, "enter"), None);
        assert_eq!(press(&mut s, "up"), Some(ListKey::Moved(4)));
        assert_eq!(press(&mut s, "ctrl-a"), Some(ListKey::All));
        assert_eq!(picked(&s), NAMES);
        assert_eq!(press(&mut s, "backspace"), Some(ListKey::Up));
        assert_eq!(press(&mut s, "alt-up"), Some(ListKey::Up));
        assert_eq!(press(&mut s, "f5"), Some(ListKey::Refresh));
        assert_eq!(press(&mut s, "x"), None);
        assert_eq!(press(&mut s, "ctrl-down"), None);
        // 빈 목록에서는 옮기지 않는다.
        assert_eq!(
            s.key(&gpui_kit::Keystroke::parse("down").unwrap(), &[]),
            None
        );
    }

    #[test]
    fn shift_range_and_arrows_carry_on_after_a_reload() {
        let mut s = Selection::default();
        s.click(3, &NAMES, Pick::default());
        press(&mut s, "shift-up");
        press(&mut s, "shift-up");
        assert_eq!(picked(&s), ["b", "c", "d"]);
        // 같은 폴더를 다시 읽었다(새 파일 "aa"가 앞에 생겨 행이 하나씩 밀림).
        let reloaded = ["a", "aa", "b", "c", "d", "e"];
        s.retain(&reloaded);
        assert_eq!(s.cursor(), Some(2), "b");
        s.key(&gpui_kit::Keystroke::parse("shift-up").unwrap(), &reloaded);
        assert_eq!(
            picked(&s),
            ["aa", "b", "c", "d"],
            "기준(d)부터의 범위가 이어진다"
        );
    }

    #[test]
    fn retain_drops_missing_names() {
        let mut s = Selection::default();
        s.select_all(&NAMES);
        s.retain(&["x", "b"]);
        assert_eq!(picked(&s), ["b"]);
        // 지금 행과 기준은 남은 것의 새 자리(1)로.
        assert_eq!(s.cursor(), Some(1));
        s.click(0, &["x", "b"], shift());
        assert_eq!(picked(&s), ["b", "x"]);
        s.retain(&["y"]);
        assert_eq!(s.cursor(), None);
    }
}
