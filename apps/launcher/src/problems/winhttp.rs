//! The transport on Windows: WinHTTP, in this process. No program is
//! started, so the token is never on a command line; it is in the request's
//! header block only for the call, which is zeroed after it. Redirects and
//! cookies are off, so the header never goes to another host.

use super::token::Token;
use super::upload::{ANSWER_MAX, HOST, Request, Response, Transport, headers};

/// WinHTTP, through the system's proxy settings.
pub struct WinHttp;

/// Lowers the calling thread's priority, its disk and memory use with it,
/// for the rest of its life: the sender is never in the way.
pub fn lower_priority() {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_PRIORITY_LOWEST,
    };
    // SAFETY: the current thread's pseudo handle, valid for the call.
    unsafe {
        if SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN).is_err() {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
        }
    }
}

impl Transport for WinHttp {
    fn send(&mut self, req: &Request, token: &Token) -> Result<Response, String> {
        let mut block: Vec<u16> = headers(req, token).encode_utf16().collect();
        let answer = send(req, &block);
        block.iter_mut().for_each(|c| *c = 0);
        std::hint::black_box(&block);
        answer.map_err(|e| token.scrub(&e))
    }
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle WinHTTP gave and nothing else closes.
            unsafe {
                let _ = windows::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// WinHTTP's error, in words a player reads.
fn words(e: &windows::core::Error) -> String {
    use windows::Win32::Networking::WinHttp::{
        ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR,
        ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT,
    };
    let code = (e.code().0 as u32) & 0xFFFF;
    let what = match code {
        ERROR_WINHTTP_NAME_NOT_RESOLVED => {
            "no internet connection, or api.github.com was not found"
        }
        ERROR_WINHTTP_CANNOT_CONNECT | ERROR_WINHTTP_CONNECTION_ERROR => {
            "the connection to GitHub failed"
        }
        ERROR_WINHTTP_TIMEOUT => "GitHub did not answer in time",
        ERROR_WINHTTP_SECURE_FAILURE => {
            "the secure connection to GitHub failed (check the PC's date and time)"
        }
        _ => return format!("Windows error {code}"),
    };
    format!("{what} (Windows error {code})")
}

fn send(req: &Request, block: &[u16]) -> Result<Response, String> {
    use windows::Win32::Networking::WinHttp::{
        INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_COOKIES,
        WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    };
    use windows::core::PCWSTR;

    let last = || words(&windows::core::Error::from_thread());
    let (agent, host) = (wide(super::upload::AGENT), wide(HOST));
    let (verb, path) = (wide(req.method), wide(&req.path));

    // SAFETY: every string is a NUL-ended UTF-16 buffer alive for its call;
    // every handle is checked before use and closed by its `Handle`, the
    // request before the connection before the session (dropped in
    // reverse order of making).
    unsafe {
        let session = Handle(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(last());
        }
        let _ = WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000);
        let connect = Handle(WinHttpConnect(
            session.0,
            PCWSTR(host.as_ptr()),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ));
        if connect.0.is_null() {
            return Err(last());
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(last());
        }
        let off = (WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES).to_ne_bytes();
        WinHttpSetOption(
            Some(request.0.cast_const()),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&off),
        )
        .map_err(|e| words(&e))?;
        let len = req.body.len() as u32;
        let body = (!req.body.is_empty()).then(|| req.body.as_ptr().cast::<core::ffi::c_void>());
        WinHttpSendRequest(request.0, Some(block), body, len, len, 0).map_err(|e| words(&e))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|e| words(&e))?;
        let mut status: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|e| words(&e))?;
        let mut answer: Vec<u8> = Vec::new();
        while answer.len() < ANSWER_MAX {
            let mut ready: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut ready).is_err() || ready == 0 {
                break;
            }
            let want = (ready as usize).min(ANSWER_MAX - answer.len());
            let mut chunk = vec![0u8; want];
            let mut got: u32 = 0;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), want as u32, &mut got).is_err()
                || got == 0
            {
                break;
            }
            answer.extend_from_slice(&chunk[..got as usize]);
        }
        Ok(Response {
            status: status as u16,
            body: String::from_utf8_lossy(&answer).into_owned(),
        })
    }
}
