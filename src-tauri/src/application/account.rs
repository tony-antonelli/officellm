use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::domain::account::{challenge, Account, AccountState, Provider, Session};
use crate::error::{AppError, AppResult};
use crate::ports::{CloudAuth, LocalDb, RedirectListener, Remote, UrlOpener};
use crate::shared::new_id;

const ONBOARDED: &str = "onboarded";

pub struct AccountService {
    db: Arc<dyn LocalDb>,
    cloud: Arc<dyn CloudAuth>,
    redirects: Arc<dyn RedirectListener>,
    opener: Arc<dyn UrlOpener>,
    attempt: AtomicU64,
}

fn device_label() -> String {
    format!(
        "OfficeLLM {} · {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    )
}

fn random_secret() -> String {
    format!("{}{}", new_id().replace('-', ""), new_id().replace('-', ""))
}

impl AccountService {
    pub fn new(
        db: Arc<dyn LocalDb>,
        cloud: Arc<dyn CloudAuth>,
        redirects: Arc<dyn RedirectListener>,
        opener: Arc<dyn UrlOpener>,
    ) -> Self {
        Self {
            db,
            cloud,
            redirects,
            opener,
            attempt: AtomicU64::new(0),
        }
    }

    pub fn state(&self) -> AppResult<AccountState> {
        Ok(AccountState {
            onboarded: self.db.get(ONBOARDED)?.as_deref() == Some("1"),
            account: self.db.load_session()?.map(|s| s.account),
            server: self.cloud.base_url(),
        })
    }

    pub fn finish_onboarding(&self) -> AppResult<AccountState> {
        self.db.set(ONBOARDED, "1")?;
        self.state()
    }

    pub fn reset_onboarding(&self) -> AppResult<AccountState> {
        self.db.set(ONBOARDED, "0")?;
        self.state()
    }

    pub fn cancel_login(&self) {
        self.attempt.fetch_add(1, Ordering::SeqCst);
    }

    pub fn login(&self, provider: &str) -> AppResult<Account> {
        let provider = Provider::parse(provider).ok_or_else(|| {
            AppError::msg(tr!(
                "Không hỗ trợ đăng nhập bằng {}.",
                "Signing in with {} is not supported.",
                provider
            ))
        })?;
        if !self
            .cloud
            .providers()?
            .iter()
            .any(|p| p == provider.as_str())
        {
            return Err(tr!(
                "Hiện chưa đăng nhập được bằng {}. Hãy chọn cách khác.",
                "The OfficeLLM server has not enabled signing in with {}.",
                provider_name(provider)
            )
            .into());
        }
        let mine = self.attempt.fetch_add(1, Ordering::SeqCst) + 1;
        let pending = self.redirects.bind()?;
        let state = new_id().replace('-', "");
        let verifier = random_secret();
        let url = format!(
            "{}/auth/{}/start?port={}&state={}&challenge={}",
            self.cloud.base_url(),
            provider.as_str(),
            pending.port(),
            state,
            challenge(&verifier)
        );
        self.opener.open(&url)?;
        let cb = pending.wait(&|| self.attempt.load(Ordering::SeqCst) != mine)?;
        if cb.state != state {
            return Err(tr!(
                "Đăng nhập chưa thành công. Hãy thử lại.",
                "The sign-in response did not match. Please try again."
            )
            .into());
        }
        if let Some(e) = cb.error {
            return Err(match e.as_str() {
                "denied" => tr!("Bạn đã huỷ đăng nhập.", "You cancelled the sign-in."),
                _ => tr!(
                    "{} không xác nhận được tài khoản. Hãy thử lại sau.",
                    "{} could not confirm your account. Please try again later.",
                    provider_name(provider)
                ),
            }
            .into());
        }
        let code = cb.code.ok_or_else(|| {
            AppError::msg(tr!(
                "Đăng nhập chưa thành công. Hãy thử lại.",
                "The server returned no sign-in code."
            ))
        })?;
        let ex = self.cloud.exchange(&code, &verifier, &device_label())?;
        let account = Account {
            provider: provider.as_str().to_string(),
            ..ex.account
        };
        self.db.save_session(&Session {
            account: account.clone(),
            token: ex.token,
            expires_at: ex.expires_at,
        })?;
        Ok(account)
    }

    pub fn refresh(&self) -> AppResult<Option<Account>> {
        let Some(s) = self.db.load_session()? else {
            return Ok(None);
        };
        match self.cloud.me(&s.token) {
            Ok(Remote::Ok(a)) => {
                let account = Account {
                    provider: s.account.provider.clone(),
                    ..a
                };
                if account != s.account {
                    self.db.save_session(&Session {
                        account: account.clone(),
                        ..s
                    })?;
                }
                Ok(Some(account))
            }
            Ok(Remote::Unauthorized) => {
                self.db.clear_session()?;
                Ok(None)
            }
            Err(_) => Ok(Some(s.account)),
        }
    }

    pub fn me(&self) -> Option<Account> {
        self.db.load_session().ok().flatten().map(|s| s.account)
    }

    pub fn token(&self) -> Option<String> {
        self.db.load_session().ok().flatten().map(|s| s.token)
    }

    pub fn logout(&self) -> AppResult<()> {
        if let Some(s) = self.db.load_session()? {
            let _ = self.cloud.logout(&s.token);
        }
        self.db.clear_session()
    }
}

fn provider_name(p: Provider) -> &'static str {
    match p {
        Provider::Google => "Google",
        Provider::Github => "GitHub",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account::Callback;
    use crate::ports::{Exchanged, PendingRedirect};
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemDb {
        kv: Mutex<HashMap<String, String>>,
        session: Mutex<Option<Session>>,
    }

    impl LocalDb for MemDb {
        fn get(&self, key: &str) -> AppResult<Option<String>> {
            Ok(self.kv.lock().unwrap().get(key).cloned())
        }
        fn set(&self, key: &str, value: &str) -> AppResult<()> {
            self.kv.lock().unwrap().insert(key.into(), value.into());
            Ok(())
        }
        fn load_session(&self) -> AppResult<Option<Session>> {
            Ok(self.session.lock().unwrap().clone())
        }
        fn save_session(&self, s: &Session) -> AppResult<()> {
            *self.session.lock().unwrap() = Some(s.clone());
            Ok(())
        }
        fn clear_session(&self) -> AppResult<()> {
            *self.session.lock().unwrap() = None;
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeCloud {
        verifier: Mutex<Option<String>>,
        me: Mutex<Option<Remote<Account>>>,
        logged_out: Mutex<Vec<String>>,
    }

    fn user(name: &str) -> Account {
        Account {
            id: "u1".into(),
            name: name.into(),
            email: Some("a@example.com".into()),
            avatar_url: None,
            provider: String::new(),
        }
    }

    impl CloudAuth for FakeCloud {
        fn base_url(&self) -> String {
            "https://api.test".into()
        }
        fn providers(&self) -> AppResult<Vec<String>> {
            Ok(vec!["google".into(), "github".into()])
        }
        fn exchange(&self, code: &str, verifier: &str, _device: &str) -> AppResult<Exchanged> {
            assert_eq!(code, "grant");
            *self.verifier.lock().unwrap() = Some(verifier.into());
            Ok(Exchanged {
                token: "olm_t".into(),
                expires_at: 1,
                account: user("An"),
            })
        }
        fn me(&self, _token: &str) -> AppResult<Remote<Account>> {
            match self.me.lock().unwrap().take() {
                Some(r) => Ok(r),
                None => Err("offline".into()),
            }
        }
        fn logout(&self, token: &str) -> AppResult<()> {
            self.logged_out.lock().unwrap().push(token.into());
            Ok(())
        }
    }

    type ReplyFn = Box<dyn Fn(&str) -> Callback + Send>;
    type Harness = (
        AccountService,
        Arc<MemDb>,
        Arc<FakeCloud>,
        Arc<Mutex<Option<String>>>,
    );

    struct Reply(Mutex<Option<ReplyFn>>);

    struct FakePending {
        opened: Arc<Mutex<Option<String>>>,
        reply: Arc<Reply>,
    }

    impl PendingRedirect for FakePending {
        fn port(&self) -> u16 {
            50123
        }
        fn wait(&self, stop: &dyn Fn() -> bool) -> AppResult<Callback> {
            let Some(f) = self.reply.0.lock().unwrap().take() else {
                while !stop() {
                    std::thread::yield_now();
                }
                return Err("cancelled".into());
            };
            let url = self.opened.lock().unwrap().clone().unwrap();
            Ok(f(&url))
        }
    }

    struct FakeRedirects {
        opened: Arc<Mutex<Option<String>>>,
        reply: Arc<Reply>,
    }

    impl RedirectListener for FakeRedirects {
        fn bind(&self) -> AppResult<Box<dyn PendingRedirect>> {
            Ok(Box::new(FakePending {
                opened: self.opened.clone(),
                reply: self.reply.clone(),
            }))
        }
    }

    struct FakeOpener(Arc<Mutex<Option<String>>>);

    impl UrlOpener for FakeOpener {
        fn open(&self, url: &str) -> AppResult<()> {
            *self.0.lock().unwrap() = Some(url.into());
            Ok(())
        }
    }

    fn query(url: &str, key: &str) -> String {
        crate::domain::account::parse_query(url.split_once('?').unwrap().1)
            .into_iter()
            .find(|(k, _)| k == key)
            .unwrap()
            .1
    }

    fn service(reply: Option<ReplyFn>) -> Harness {
        let db = Arc::new(MemDb::default());
        let cloud = Arc::new(FakeCloud::default());
        let opened = Arc::new(Mutex::new(None));
        let svc = AccountService::new(
            db.clone(),
            cloud.clone(),
            Arc::new(FakeRedirects {
                opened: opened.clone(),
                reply: Arc::new(Reply(Mutex::new(reply))),
            }),
            Arc::new(FakeOpener(opened.clone())),
        );
        (svc, db, cloud, opened)
    }

    fn ok_reply() -> Option<ReplyFn> {
        Some(Box::new(|url: &str| Callback {
            code: Some("grant".into()),
            state: query(url, "state"),
            error: None,
        }))
    }

    #[test]
    fn onboarding_is_remembered() {
        let (svc, ..) = service(None);
        assert!(!svc.state().unwrap().onboarded);
        assert!(svc.finish_onboarding().unwrap().onboarded);
        assert!(svc.state().unwrap().onboarded);
        assert!(!svc.reset_onboarding().unwrap().onboarded);
    }

    #[test]
    fn login_opens_browser_and_stores_session() {
        let (svc, db, cloud, opened) = service(ok_reply());
        let a = svc.login("github").unwrap();
        assert_eq!(a.provider, "github");
        let url = opened.lock().unwrap().clone().unwrap();
        assert!(url.starts_with("https://api.test/auth/github/start?port=50123&"));
        let verifier = cloud.verifier.lock().unwrap().clone().unwrap();
        assert_eq!(query(&url, "challenge"), challenge(&verifier));
        assert_eq!(db.load_session().unwrap().unwrap().token, "olm_t");
        assert_eq!(svc.state().unwrap().account.unwrap().name, "An");
    }

    #[test]
    fn login_rejects_mismatched_state_and_errors() {
        let cases: Vec<ReplyFn> = vec![
            Box::new(|_| Callback {
                code: Some("grant".into()),
                state: "other".into(),
                error: None,
            }),
            Box::new(|u: &str| Callback {
                code: None,
                state: query(u, "state"),
                error: Some("denied".into()),
            }),
            Box::new(|u: &str| Callback {
                code: None,
                state: query(u, "state"),
                error: None,
            }),
        ];
        for reply in cases {
            let (svc, db, ..) = service(Some(reply));
            assert!(svc.login("google").is_err());
            assert!(db.load_session().unwrap().is_none());
        }
        let (svc, ..) = service(None);
        assert!(svc.login("facebook").is_err());
    }

    #[test]
    fn cancel_stops_a_waiting_login() {
        let (svc, ..) = service(None);
        let svc = Arc::new(svc);
        let s2 = svc.clone();
        let t = std::thread::spawn(move || s2.login("google"));
        while svc.attempt.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        svc.cancel_login();
        assert!(t.join().unwrap().is_err());
    }

    #[test]
    fn refresh_updates_keeps_offline_and_clears_revoked() {
        let (svc, db, cloud, _) = service(ok_reply());
        svc.login("google").unwrap();

        *cloud.me.lock().unwrap() = Some(Remote::Ok(user("An Nguyễn")));
        let a = svc.refresh().unwrap().unwrap();
        assert_eq!(
            (a.name.as_str(), a.provider.as_str()),
            ("An Nguyễn", "google")
        );
        assert_eq!(
            db.load_session().unwrap().unwrap().account.name,
            "An Nguyễn"
        );

        assert_eq!(svc.refresh().unwrap().unwrap().name, "An Nguyễn");

        *cloud.me.lock().unwrap() = Some(Remote::Unauthorized);
        assert!(svc.refresh().unwrap().is_none());
        assert!(db.load_session().unwrap().is_none());
    }

    #[test]
    fn logout_revokes_remotely_and_clears_locally() {
        let (svc, db, cloud, _) = service(ok_reply());
        svc.login("google").unwrap();
        svc.logout().unwrap();
        assert_eq!(*cloud.logged_out.lock().unwrap(), vec!["olm_t".to_string()]);
        assert!(db.load_session().unwrap().is_none());
    }
}
