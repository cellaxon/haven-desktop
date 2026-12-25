//! 자식 프로세스를 앱 수명에 묶는다.
//!
//! Windows Job Object에 `KILL_ON_JOB_CLOSE`를 걸고 자식 프로세스를 넣는다. 핸들은 일부러
//! 닫지 않으므로, 앱이 어떤 식으로 끝나든(강제 종료 포함) 운영체제가 핸들을 닫으면서
//! 작업 안의 프로세스를 모두 끝낸다.
//!
//! 앱 자신을 작업에 넣지 않는 이유: 나중에 앱에서 브라우저 같은 외부 프로그램을 열면
//! 그 프로그램까지 앱과 함께 종료되기 때문이다.

use std::process::Child;

/// 자식 프로세스를 작업에 넣는다. 실패하면 `false`(앱 종료 시 정리를 보장하지 못함).
pub fn assign(child: &Child) -> bool {
    imp::assign(child)
}

#[cfg(windows)]
mod imp {
    use std::os::windows::io::AsRawHandle as _;
    use std::process::Child;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    struct Job(HANDLE);
    // 작업 핸들은 프로세스 전역에서 읽기만 한다.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    static JOB: OnceLock<Option<Job>> = OnceLock::new();

    fn job() -> Option<&'static Job> {
        JOB.get_or_init(|| unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                crate::diag::warn(
                    "Job Object를 만들 수 없음: 앱 종료 시 자식 프로세스 정리를 보장하지 못함",
                );
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                crate::diag::warn(
                    "Job Object 설정 실패: 앱 종료 시 자식 프로세스 정리를 보장하지 못함",
                );
                return None;
            }
            Some(Job(handle))
        })
        .as_ref()
    }

    pub fn assign(child: &Child) -> bool {
        let Some(job) = job() else { return false };
        let ok = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) };
        if ok == 0 {
            crate::diag::warn(&format!(
                "자식 프로세스 {}를 Job Object에 넣지 못함",
                child.id()
            ));
        }
        ok != 0
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn assign(_: &std::process::Child) -> bool {
        false
    }
}
