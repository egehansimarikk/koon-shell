//! Password verification through Linux-PAM, loaded at runtime.
//!
//! `libpam.so.0` is opened with `dlopen` the first time it is needed, the
//! same way Wayland and EGL are loaded: building needs no PAM headers, no
//! bindgen/libclang, and binaries keep linking only libc. Only the handful
//! of client functions a screen locker needs are bound.
//!
//! PAM blocks: modules sleep after a failure, query sssd or wait for a
//! finger on the reader. [`check`] runs it in a process of its own
//! ([`serve`]) and reports what happens as a stream. Only a process can be
//! stopped at any point: a check that merely went without its password would
//! carry on, fail, and count as a failed login (`pam_faillock`).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::ptr;
use std::sync::OnceLock;

use futures::{Stream, StreamExt, stream};
use libloading::Library;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

const PAM_SUCCESS: c_int = 0;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_BUF_ERR: c_int = 5;
const PAM_CONV_ERR: c_int = 19;
const PAM_REFRESH_CRED: c_int = 0x0010;

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type ConvFn = unsafe extern "C" fn(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata: *mut c_void,
) -> c_int;

#[repr(C)]
struct PamConv {
    conv: ConvFn,
    appdata_ptr: *mut c_void,
}

#[repr(C)]
struct PamHandle {
    _private: [u8; 0],
}

type StartFn = unsafe extern "C" fn(
    service: *const c_char,
    user: *const c_char,
    conv: *const PamConv,
    handle: *mut *mut PamHandle,
) -> c_int;
type HandleFlagsFn = unsafe extern "C" fn(handle: *mut PamHandle, flags: c_int) -> c_int;
type EndFn = unsafe extern "C" fn(handle: *mut PamHandle, status: c_int) -> c_int;
type StrErrorFn = unsafe extern "C" fn(handle: *mut PamHandle, errnum: c_int) -> *const c_char;

struct Pam {
    start: StartFn,
    authenticate: HandleFlagsFn,
    setcred: HandleFlagsFn,
    end: EndFn,
    strerror: StrErrorFn,
    // Keeps the function pointers above valid for the life of the process.
    _lib: Library,
}

fn load() -> Result<Pam, String> {
    // SAFETY: libpam has no library constructors with preconditions, and the
    // symbol types below match the Linux-PAM <security/pam_appl.h> ABI.
    unsafe {
        let lib = Library::new("libpam.so.0").map_err(|e| format!("cannot load libpam: {e}"))?;
        fn get<T: Copy>(lib: &Library, name: &[u8]) -> Result<T, String> {
            // SAFETY: caller guarantees `T` matches the symbol's C signature.
            unsafe { lib.get::<T>(name).map(|s| *s) }.map_err(|e| format!("libpam: {e}"))
        }
        Ok(Pam {
            start: get::<StartFn>(&lib, b"pam_start\0")?,
            authenticate: get::<HandleFlagsFn>(&lib, b"pam_authenticate\0")?,
            setcred: get::<HandleFlagsFn>(&lib, b"pam_setcred\0")?,
            end: get::<EndFn>(&lib, b"pam_end\0")?,
            strerror: get::<StrErrorFn>(&lib, b"pam_strerror\0")?,
            _lib: lib,
        })
    }
}

fn pam() -> Result<&'static Pam, String> {
    static PAM: OnceLock<Result<Pam, String>> = OnceLock::new();
    PAM.get_or_init(load).as_ref().map_err(Clone::clone)
}

/// Is libpam available at runtime?
pub fn available() -> bool {
    pam().is_ok()
}

/// A password buffer that is wiped when dropped.
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(password: &str) -> Self {
        Secret(password.as_bytes().to_vec())
    }

    /// The password itself, to hand to an authentication helper.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            // SAFETY: `b` is a valid, aligned &mut u8.
            unsafe { ptr::write_volatile(b, 0) };
        }
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// Data shared with the conversation callback.
struct Conversation {
    password: CString,
    /// Info/error texts PAM wants shown since it last asked for the password.
    messages: Vec<String>,
    /// Its notice that the account is locked, whenever that came: the
    /// password makes no difference then.
    locked: Option<String>,
    report: Box<dyn FnMut(Progress)>,
}

impl Conversation {
    /// What to tell the user after a failure PAM itself calls `generic`.
    fn failure(&self, generic: String) -> String {
        let reason = self.locked.as_ref().or(self.messages.last());
        reason.cloned().unwrap_or(generic)
    }
}

/// Does `text` say that the account is locked ("The account is locked due to 3
/// failed logins.")? Always English: we never call `setlocale`.
fn is_lockout(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("locked"))
}

/// What [`check`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// PAM wants this shown ("Place your finger on the reader").
    Message(String),
    Done(Result<(), AuthError>),
}

unsafe extern "C" fn converse(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata: *mut c_void,
) -> c_int {
    if num_msg <= 0 || msg.is_null() || resp.is_null() || appdata.is_null() {
        return PAM_CONV_ERR;
    }
    let n = num_msg as usize;
    // SAFETY: PAM passes the `Conversation` we registered in `authenticate`;
    // the response array is allocated with calloc because PAM frees it (and
    // every `resp` string) with free().
    unsafe {
        let conv = &mut *(appdata as *mut Conversation);
        let replies = libc::calloc(n, size_of::<PamResponse>()) as *mut PamResponse;
        if replies.is_null() {
            return PAM_BUF_ERR;
        }
        for i in 0..n {
            // Linux-PAM passes an array of pointers to messages.
            let m = &**msg.add(i);
            let text = if m.msg.is_null() {
                String::new()
            } else {
                CStr::from_ptr(m.msg).to_string_lossy().into_owned()
            };
            match m.msg_style {
                // Any echo-off prompt is the password; an echo-on prompt
                // (user name) gets an empty answer since the user is fixed.
                PAM_PROMPT_ECHO_OFF => {
                    conv.messages.clear();
                    (*replies.add(i)).resp = libc::strdup(conv.password.as_ptr());
                }
                PAM_PROMPT_ECHO_ON => {
                    (*replies.add(i)).resp = libc::strdup(c"".as_ptr());
                }
                PAM_ERROR_MSG | PAM_TEXT_INFO => {
                    if !text.trim().is_empty() {
                        let text = text.trim().to_string();
                        (conv.report)(Progress::Message(text.clone()));
                        if is_lockout(&text) {
                            conv.locked = Some(text.clone());
                        }
                        conv.messages.push(text);
                    }
                }
                _ => {
                    for j in 0..i {
                        let r = (*replies.add(j)).resp;
                        if !r.is_null() {
                            libc::free(r as *mut c_void);
                        }
                    }
                    libc::free(replies as *mut c_void);
                    return PAM_CONV_ERR;
                }
            }
            if matches!(m.msg_style, PAM_PROMPT_ECHO_OFF | PAM_PROMPT_ECHO_ON)
                && (*replies.add(i)).resp.is_null()
            {
                libc::free(replies as *mut c_void);
                return PAM_BUF_ERR;
            }
        }
        *resp = replies;
    }
    PAM_SUCCESS
}

/// Why authentication failed, ready to show to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthError(pub String);

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Pick the PAM service: `preferred` if `/etc/pam.d` or `/usr/lib/pam.d`
/// has a file for it, else `login` (present on every distribution).
pub fn resolve_service(preferred: &str) -> String {
    let exists = |name: &str| {
        ["/etc/pam.d", "/usr/lib/pam.d", "/usr/share/pam.d"]
            .iter()
            .any(|dir| Path::new(dir).join(name).is_file())
    };
    if !preferred.is_empty() && exists(preferred) {
        preferred.to_string()
    } else {
        log::warn!("PAM service '{preferred}' not installed; falling back to 'login'");
        "login".to_string()
    }
}

/// Verify `password` for `user` against PAM `service` (blocking).
///
/// Runs `pam_authenticate`, then refreshes credentials (`PAM_REFRESH_CRED`,
/// e.g. Kerberos tickets). Like other screen lockers it deliberately skips
/// `pam_acct_mgmt`: an expired password must not lock a user out of the
/// session they are already logged into.
fn authenticate(
    service: &str,
    user: &str,
    password: &Secret,
    report: Box<dyn FnMut(Progress)>,
) -> Result<(), AuthError> {
    let pam = pam().map_err(AuthError)?;
    let service_c = CString::new(service).map_err(|_| AuthError("invalid service".into()))?;
    let user_c = CString::new(user).map_err(|_| AuthError("invalid user name".into()))?;
    let password_c = CString::new(password.0.clone())
        .map_err(|_| AuthError("password contains a NUL byte".into()))?;

    let mut conversation = Box::new(Conversation {
        password: password_c,
        messages: Vec::new(),
        locked: None,
        report,
    });
    let conv = PamConv {
        conv: converse,
        appdata_ptr: &mut *conversation as *mut Conversation as *mut c_void,
    };

    let mut handle: *mut PamHandle = ptr::null_mut();
    // SAFETY: all pointers are valid for the duration of the PAM transaction;
    // `conversation` outlives `pam_end`.
    let result = unsafe {
        let rc = (pam.start)(service_c.as_ptr(), user_c.as_ptr(), &conv, &mut handle);
        if rc != PAM_SUCCESS || handle.is_null() {
            return Err(AuthError(format!("pam_start failed ({rc})")));
        }
        let rc = (pam.authenticate)(handle, 0);
        if rc == PAM_SUCCESS {
            // Failure to refresh credentials must not keep the user locked out.
            let _ = (pam.setcred)(handle, PAM_REFRESH_CRED);
        }
        let message = if rc == PAM_SUCCESS {
            None
        } else {
            let s = (pam.strerror)(handle, rc);
            Some(if s.is_null() {
                format!("authentication failed ({rc})")
            } else {
                CStr::from_ptr(s).to_string_lossy().into_owned()
            })
        };
        (pam.end)(handle, rc);
        match message {
            None => Ok(()),
            Some(m) => Err(m),
        }
    };

    // Wipe our copy of the password.
    let mut bytes = std::mem::take(&mut conversation.password).into_bytes_with_nul();
    for b in bytes.iter_mut() {
        // SAFETY: valid &mut u8.
        unsafe { ptr::write_volatile(b, 0) };
    }

    result.map_err(|generic| {
        // Prefer a module's own explanation ("account locked…") if it gave one.
        AuthError(conversation.failure(generic))
    })
}

/// How [`serve`] sends a [`Progress`]: one of these, the text, a NUL.
const MESSAGE: u8 = b'M';
const FAILURE: u8 = b'F';
const SUCCESS: u8 = b'S';

fn encode(progress: &Progress) -> Vec<u8> {
    let (kind, text) = match progress {
        Progress::Message(text) => (MESSAGE, text.as_str()),
        Progress::Done(Err(AuthError(text))) => (FAILURE, text.as_str()),
        Progress::Done(Ok(())) => (SUCCESS, ""),
    };
    let text = text.bytes().filter(|b| *b != 0);
    [kind].into_iter().chain(text).chain([0]).collect()
}

/// Anything but a complete record is a failure.
fn decode(record: &[u8]) -> Progress {
    let text = |text: &[u8]| String::from_utf8_lossy(text).into_owned();
    match record {
        [MESSAGE, message @ .., 0] => Progress::Message(text(message)),
        [FAILURE, why @ .., 0] => Progress::Done(Err(AuthError(text(why)))),
        [SUCCESS, 0] => Progress::Done(Ok(())),
        _ => failed("it ended unexpectedly"),
    }
}

fn failed(why: impl std::fmt::Display) -> Progress {
    Progress::Done(Err(AuthError(format!("password check failed: {why}"))))
}

/// A running helper. Dropping it kills the process.
struct Helper {
    _process: Child,
    /// Open for as long as the check is wanted.
    _input: ChildStdin,
    output: BufReader<ChildStdout>,
}

async fn start(mut helper: Command, password: &Secret) -> io::Result<Helper> {
    if password.expose().contains(&0) {
        return Err(io::Error::other("the password contains a NUL byte"));
    }
    let mut process = helper
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let pipes = process.stdin.take().zip(process.stdout.take());
    let (mut input, output) = pipes.ok_or(io::ErrorKind::BrokenPipe)?;
    input.write_all(password.expose()).await?;
    input.write_all(&[0]).await?;
    Ok(Helper {
        _process: process,
        _input: input,
        output: BufReader::new(output),
    })
}

/// Verify `password` with `helper`, a command that calls [`serve`], and report
/// PAM's messages as they come. The last item is [`Progress::Done`].
///
/// Nothing happens before the stream is polled. Dropping it ends the check at
/// once, wherever PAM is: it leaves no failed login behind.
pub fn check(helper: Command, password: Secret) -> impl Stream<Item = Progress> + Send + 'static {
    stream::once(async move {
        let helper = match start(helper, &password).await {
            Ok(helper) => helper,
            Err(err) => return stream::iter([failed(err)]).boxed(),
        };
        stream::unfold(Some(helper), async |helper| {
            let mut helper = helper?;
            let mut record = Vec::new();
            let progress = match helper.output.read_until(0, &mut record).await {
                Ok(_) => decode(&record),
                Err(err) => failed(err),
            };
            let more = matches!(progress, Progress::Message(_));
            Some((progress, more.then_some(helper)))
        })
        .boxed()
    })
    .flatten()
}

/// The other end of [`check`]: verify the password that comes from `input` for
/// `user` against PAM `service` and report to `output`.
///
/// Ends the process when `input` is closed, so a check doesn't outlive the
/// lock screen that wanted it. PAM modules must not have either file.
pub fn serve(service: &str, user: &str, mut input: File, mut output: File) -> io::Result<()> {
    // One buffer that never moves: the password is wiped from it.
    let mut password = Secret(Vec::with_capacity(4096));
    let mut byte = [0];
    loop {
        input.read_exact(&mut byte)?;
        if byte == [0] {
            break;
        }
        password.0.push(byte[0]);
    }
    std::thread::Builder::new()
        .name("abandoned".into())
        .spawn(move || {
            let _ = io::copy(&mut input, &mut io::sink());
            // SAFETY: ends the process without running exit handlers, which
            // PAM in the other thread may still need.
            unsafe { libc::_exit(1) };
        })?;
    let mut messages = output.try_clone()?;
    let report = Box::new(move |progress| {
        let _ = messages.write_all(&encode(&progress));
    });
    let result = authenticate(service, user, &password, report);
    output.write_all(&encode(&Progress::Done(result)))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn secret_debug_hides_content() {
        let s = Secret::new("hunter2");
        assert_eq!(format!("{s:?}"), "Secret(…)");
    }

    #[test]
    fn loads_libpam_when_installed() {
        let installed = ["/lib", "/usr/lib", "/lib64", "/usr/lib64"]
            .iter()
            .flat_map(|d| {
                [
                    format!("{d}/libpam.so.0"),
                    format!("{d}/x86_64-linux-gnu/libpam.so.0"),
                ]
            })
            .any(|p| Path::new(&p).exists());
        if installed {
            // dlopen + every symbol resolves.
            assert!(available(), "{:?}", pam().err());
        }
    }

    fn say(conversation: &mut Conversation, style: c_int, text: &CStr) -> Result<String, c_int> {
        let message = PamMessage {
            msg_style: style,
            msg: text.as_ptr(),
        };
        let mut messages = [&raw const message];
        let mut reply = ptr::null_mut();
        let data = &raw mut *conversation;
        // SAFETY: one message and the conversation it is meant for, as PAM
        // passes them; the reply is freed as PAM does.
        unsafe {
            let rc = converse(1, messages.as_mut_ptr(), &mut reply, data.cast());
            if rc != PAM_SUCCESS {
                return Err(rc);
            }
            let text = (*reply).resp;
            let answer = if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            };
            libc::free(text.cast());
            libc::free(reply.cast());
            Ok(answer)
        }
    }

    fn conversation() -> (Conversation, mpsc::Receiver<Progress>) {
        let (sender, events) = mpsc::channel();
        let conversation = Conversation {
            password: c"hunter2".into(),
            messages: Vec::new(),
            locked: None,
            report: Box::new(move |progress| sender.send(progress).unwrap()),
        };
        (conversation, events)
    }

    #[test]
    fn messages_are_passed_on_at_once() {
        let (mut conversation, events) = conversation();
        say(&mut conversation, PAM_TEXT_INFO, c"Touch the reader ").unwrap();
        assert_eq!(
            events.try_recv().ok(),
            Some(Progress::Message("Touch the reader".into()))
        );
    }

    #[test]
    fn a_failure_is_not_blamed_on_an_earlier_step() {
        let (mut conversation, _events) = conversation();
        say(&mut conversation, PAM_TEXT_INFO, c"Touch the reader").unwrap();
        assert_eq!(
            say(&mut conversation, PAM_PROMPT_ECHO_OFF, c"Password: "),
            Ok("hunter2".into())
        );
        assert_eq!(conversation.failure("wrong".into()), "wrong");
        say(&mut conversation, PAM_ERROR_MSG, c"locked for 10 minutes").unwrap();
        assert_eq!(
            conversation.failure("wrong".into()),
            "locked for 10 minutes"
        );
    }

    /// `pam_faillock preauth` says so before the password is asked for, and
    /// how long it lasts after that.
    #[test]
    fn a_locked_account_explains_the_failure() {
        let (mut conversation, _events) = conversation();
        let locked = "The account is locked due to 3 failed logins.";
        say(
            &mut conversation,
            PAM_TEXT_INFO,
            c"The account is locked due to 3 failed logins.",
        )
        .unwrap();
        say(
            &mut conversation,
            PAM_TEXT_INFO,
            c"(10 minutes left to unlock)",
        )
        .unwrap();
        assert_eq!(conversation.failure("wrong".into()), locked);
        say(&mut conversation, PAM_TEXT_INFO, c"Touch the reader").unwrap();
        say(&mut conversation, PAM_PROMPT_ECHO_OFF, c"Password: ").unwrap();
        assert_eq!(conversation.failure("wrong".into()), locked);
    }

    /// A stand-in for the process that calls [`serve`].
    fn helper(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    async fn report(script: &str) -> Vec<Progress> {
        check(helper(script), Secret::new("hunter2"))
            .collect()
            .await
    }

    #[test]
    fn reports_survive_the_pipe() {
        for progress in [
            Progress::Message("Parmağınızı\nokutun".into()),
            Progress::Done(Err(AuthError("locked".into()))),
            Progress::Done(Err(AuthError(String::new()))),
            Progress::Done(Ok(())),
        ] {
            assert_eq!(decode(&encode(&progress)), progress);
        }
    }

    #[tokio::test]
    async fn a_check_passes_the_password_on_and_ends_with_its_result() {
        let script = r#"
            [ "$(head -c 8 | tr '\0' .)" = hunter2. ] || exit 1
            printf 'MTouch the reader\0S\0Mlate\0'"#;
        let events = [
            Progress::Message("Touch the reader".into()),
            Progress::Done(Ok(())),
        ];
        assert_eq!(report(script).await, events);
    }

    #[tokio::test]
    async fn a_helper_that_breaks_never_unlocks() {
        for script in ["exit 0", "printf S", "printf 'Sure\\0'", "printf '\\0'"] {
            let events = report(script).await;
            assert!(
                matches!(events[..], [Progress::Done(Err(_))]),
                "{script}: {events:?}"
            );
        }
        for (program, password) in [("/koon/missing", "x"), ("cat", "S\0")] {
            let events = check(Command::new(program), Secret::new(password));
            let events: Vec<_> = events.collect().await;
            assert!(matches!(events[..], [Progress::Done(Err(_))]), "{events:?}");
        }
    }

    #[tokio::test]
    async fn an_abandoned_check_is_ended_at_once() {
        let script = r#"printf "M$$\0"; exec sleep 30"#;
        let mut events = Box::pin(check(helper(script), Secret::new("x")));
        let Some(Progress::Message(pid)) = events.next().await else {
            panic!("no message");
        };
        let running = || {
            // A process that ended stays as a zombie until it is reaped.
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .is_ok_and(|stat| !stat.contains(") Z "))
        };
        assert!(running());
        drop(events);
        for _ in 0..100 {
            if !running() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("still running");
    }

    #[test]
    fn unknown_service_falls_back_to_login() {
        assert_eq!(resolve_service("koon-definitely-missing"), "login");
    }
}
