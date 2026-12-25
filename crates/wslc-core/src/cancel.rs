//! 실행 중인 명령 취소.
//!
//! 파일 복사·이미지 저장처럼 오래 걸리는 단발 명령은 [`Backend`](crate::Backend)의 각 함수에 취소
//! 인자를 더하는 대신, 부르는 스레드에 [`CancelToken`]을 걸어 둔다([`scope`]). 그 스레드에서 도는
//! [`Runner`](crate::Runner)의 단발 명령은 토큰이 취소되면 프로세스를 끝내고 [`Error::Cancelled`]를
//! 돌려준다. 이미 취소된 토큰이면 프로세스를 띄우지도 않는다. 백엔드(wslc, Docker, 엔진 고르기)는
//! 바꾸지 않아도 되고, 임시 파일에 쓰는 일(`save`, `export`)은 실패와 같이 임시 파일을 지운다.
//!
//! 스트림([`Stream`](crate::Stream))은 버리면 끝나므로 이것을 쓰지 않는다.
//!
//! [`Error::Cancelled`]: crate::Error::Cancelled

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 취소 신호. 복제한 것끼리 같은 신호를 나눈다.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

thread_local! {
    static CURRENT: RefCell<Option<CancelToken>> = const { RefCell::new(None) };
}

/// `run`을 부르는 동안 이 스레드의 단발 명령을 `token`으로 취소할 수 있게 한다. 끝나면(패닉해도)
/// 앞의 상태로 돌린다.
pub fn scope<R>(token: &CancelToken, run: impl FnOnce() -> R) -> R {
    struct Restore(Option<CancelToken>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            CURRENT.with(|current| *current.borrow_mut() = previous);
        }
    }
    let previous = CURRENT.with(|current| current.borrow_mut().replace(token.clone()));
    let _restore = Restore(previous);
    run()
}

/// 이 스레드에 걸린 토큰. [`Runner`](crate::Runner)를 쓰지 않는 백엔드(시험용 가짜 등)가 취소를
/// 따르거나 흉내 낼 때 쓴다.
pub fn current() -> Option<CancelToken> {
    CURRENT.with(|current| current.borrow().clone())
}

/// 이 스레드에 걸린 토큰이 취소됐는가.
pub fn requested() -> bool {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_applies_only_inside_and_restores_the_outer_token() {
        let outer = CancelToken::new();
        let inner = CancelToken::new();
        inner.cancel();
        assert!(!requested());
        scope(&outer, || {
            assert!(!requested());
            scope(&inner, || assert!(requested()));
            assert!(!requested(), "안쪽이 끝나면 바깥 토큰으로");
            outer.cancel();
            assert!(requested());
        });
        assert!(!requested());
    }
}
