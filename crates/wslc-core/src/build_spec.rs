//! `wslc build`, 레지스트리 로그인 양식 검증.

use std::path::Path;

use crate::i18n::tr;
use crate::run_spec::{check_image_ref, FormError};

fn err(field: &'static str, message: impl Into<String>) -> FormError {
    FormError {
        field,
        message: message.into(),
    }
}

/// 빌드 양식. 경로는 Windows 절대 경로.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildForm {
    /// 빌드 컨텍스트 폴더.
    pub context: String,
    /// 비우면 컨텍스트의 Dockerfile.
    pub dockerfile: String,
    /// 붙일 태그. 비우면 태그 없이 만든다.
    pub tag: String,
    /// 한 줄에 하나 `KEY=VALUE`.
    pub build_args: String,
    pub no_cache: bool,
    /// 기반 이미지를 항상 새로 받는다.
    pub pull: bool,
    /// 다단계 빌드에서 멈출 단계(`--target`). 비우면 마지막 단계.
    pub target: String,
}

/// 절대 경로이고 옵션처럼 보이지 않아야 한다.
fn check_path<'a>(field: &'static str, path: &'a str) -> Result<&'a str, FormError> {
    let path = path.trim();
    if path.is_empty() {
        return Err(err(field, tr("경로를 입력하세요.", "Enter a path.")));
    }
    if path.starts_with('-') || !Path::new(path).is_absolute() {
        return Err(err(
            field,
            crate::tr!(
                "절대 경로가 아닙니다: {path}",
                "Not an absolute path: {path}"
            ),
        ));
    }
    Ok(path)
}

impl BuildForm {
    /// `build` 인자. 진행 상황을 줄 단위로 받기 위해 `--progress plain`을 쓴다.
    pub fn to_args(&self) -> Result<Vec<String>, FormError> {
        let context = check_path(tr("컨텍스트", "Context"), &self.context)?;
        let mut args = vec![
            "build".to_string(),
            "--progress".to_string(),
            "plain".to_string(),
        ];
        let tag = self.tag.trim();
        if !tag.is_empty() {
            let tag = check_image_ref(tag).map_err(|e| err(tr("태그", "Tag"), e.message))?;
            args.extend(["--tag".to_string(), tag.to_string()]);
        }
        if !self.dockerfile.trim().is_empty() {
            let file = check_path("Dockerfile", &self.dockerfile)?;
            args.extend(["--file".to_string(), file.to_string()]);
        }
        for line in self
            .build_args
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            let key = line.split_once('=').map_or(line, |(k, _)| k);
            let valid = key
                .chars()
                .next()
                .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
                && key.chars().all(|c| c == '_' || c.is_ascii_alphanumeric());
            if !valid {
                return Err(err(
                    tr("빌드 인자", "Build args"),
                    crate::tr!(
                        "'{key}'은(는) 인자 이름으로 쓸 수 없습니다.",
                        "'{key}' can't be used as an argument name."
                    ),
                ));
            }
            args.extend(["--build-arg".to_string(), line.to_string()]);
        }
        let target = self.target.trim();
        if !target.is_empty() {
            if target.starts_with('-') || target.chars().any(char::is_whitespace) {
                return Err(err(
                    tr("빌드 단계", "Target stage"),
                    crate::tr!(
                        "'{target}'은(는) 단계 이름으로 쓸 수 없습니다.",
                        "'{target}' can't be used as a stage name."
                    ),
                ));
            }
            args.extend(["--target".to_string(), target.to_string()]);
        }
        if self.no_cache {
            args.push("--no-cache".to_string());
        }
        if self.pull {
            args.push("--pull".to_string());
        }
        args.push(context.to_string());
        Ok(args)
    }
}

/// 레지스트리 로그인 양식. 암호는 인자로 넘기지 않고 표준 입력으로 넘긴다.
#[derive(Debug, Clone, Default)]
pub struct LoginForm {
    /// 비우면 wslc의 기본 레지스트리.
    pub server: String,
    pub username: String,
    pub password: String,
}

impl LoginForm {
    /// `registry login` 인자(암호 제외).
    pub fn to_args(&self) -> Result<Vec<String>, FormError> {
        let username = self.username.trim();
        if username.is_empty() {
            return Err(err(
                tr("사용자 이름", "Username"),
                tr("사용자 이름을 입력하세요.", "Enter a username."),
            ));
        }
        if username.starts_with('-') || username.chars().any(char::is_whitespace) {
            return Err(err(
                tr("사용자 이름", "Username"),
                tr(
                    "공백이 있거나 -로 시작할 수 없습니다.",
                    "Can't contain spaces or start with -.",
                ),
            ));
        }
        if self.password.is_empty() {
            return Err(err(
                tr("암호", "Password"),
                tr("암호 또는 토큰을 입력하세요.", "Enter a password or token."),
            ));
        }
        let mut args = vec![
            "registry".to_string(),
            "login".to_string(),
            "--username".to_string(),
            username.to_string(),
            "--password-stdin".to_string(),
        ];
        let server = self.server.trim();
        if !server.is_empty() {
            check_server(server)?;
            args.push(server.to_string());
        }
        Ok(args)
    }
}

/// 레지스트리 주소. 예: `ghcr.io`, `localhost:5000`.
pub fn check_server(server: &str) -> Result<&str, FormError> {
    let ok = !server.starts_with('-')
        && server
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '/' | '_'));
    if ok && !server.is_empty() {
        Ok(server)
    } else {
        Err(err(
            tr("서버", "Server"),
            crate::tr!(
                "레지스트리 주소 형식이 아닙니다: {server}",
                "Not a valid registry address: {server}"
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_args_in_order() {
        let form = BuildForm {
            context: r"C:\src\app".into(),
            dockerfile: r"C:\src\app\docker\Dockerfile.prod".into(),
            tag: "app:1.0".into(),
            build_args: "VERSION=1.0\nHTTP_PROXY".into(),
            no_cache: true,
            pull: true,
            target: "prod".into(),
        };
        assert_eq!(
            form.to_args().unwrap(),
            [
                "build",
                "--progress",
                "plain",
                "--tag",
                "app:1.0",
                "--file",
                r"C:\src\app\docker\Dockerfile.prod",
                "--build-arg",
                "VERSION=1.0",
                "--build-arg",
                "HTTP_PROXY",
                "--target",
                "prod",
                "--no-cache",
                "--pull",
                r"C:\src\app",
            ]
        );
    }

    #[test]
    fn build_rejects_relative_or_option_like_paths() {
        let field = |f: BuildForm| f.to_args().unwrap_err().field;
        assert_eq!(field(BuildForm::default()), "컨텍스트");
        assert_eq!(
            field(BuildForm {
                context: "relative\\dir".into(),
                ..Default::default()
            }),
            "컨텍스트"
        );
        assert_eq!(
            field(BuildForm {
                context: "--file".into(),
                ..Default::default()
            }),
            "컨텍스트"
        );
        assert_eq!(
            field(BuildForm {
                context: r"C:\a".into(),
                tag: "-x".into(),
                ..Default::default()
            }),
            "태그"
        );
        assert_eq!(
            field(BuildForm {
                context: r"C:\a".into(),
                build_args: "1X=2".into(),
                ..Default::default()
            }),
            "빌드 인자"
        );
    }

    #[test]
    fn login_never_puts_the_password_in_args() {
        let form = LoginForm {
            server: "ghcr.io".into(),
            username: "me".into(),
            password: "s3cret".into(),
        };
        let args = form.to_args().unwrap();
        assert_eq!(
            args,
            [
                "registry",
                "login",
                "--username",
                "me",
                "--password-stdin",
                "ghcr.io"
            ]
        );
        assert!(!args.iter().any(|a| a.contains("s3cret")));

        let field = |f: LoginForm| f.to_args().unwrap_err().field;
        assert_eq!(field(LoginForm::default()), "사용자 이름");
        assert_eq!(
            field(LoginForm {
                username: "me".into(),
                ..Default::default()
            }),
            "암호"
        );
        assert_eq!(
            field(LoginForm {
                username: "me".into(),
                password: "x".into(),
                server: "-v".into(),
            }),
            "서버"
        );
    }
}
