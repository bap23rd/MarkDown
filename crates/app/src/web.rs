//! Pictures from the web, and from other computers on the network.
//!
//! Each is downloaded once a run, on a thread of its own, into a temporary
//! file that is then treated like any picture on disk. Nothing is sent but the
//! request: no cookies and no sign-in.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR};

/// Larger than any sensible picture.
const LARGEST: usize = 20 << 20;

/// `None` while on the way, and for good if it failed.
static FETCHED: LazyLock<Mutex<HashMap<String, Option<PathBuf>>>> = LazyLock::new(Default::default);
static ARRIVED: AtomicU64 = AtomicU64::new(0);

pub fn is_web(src: &str) -> bool {
    let start = |scheme: &str| src.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme));
    start("http://") || start("https://")
}

/// Goes up each time a picture arrives, so that pages know to lay out again.
pub fn arrivals() -> u64 {
    ARRIVED.load(Ordering::Acquire)
}

/// An address with nothing in it that could pass for something else.
pub fn spelt_out(link: &str) -> String {
    let mut out = String::new();
    for c in link.chars() {
        if c.is_ascii_graphic() {
            out.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                out += &format!("%{byte:02X}");
            }
        }
    }
    out
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// The downloaded file, if it is here. Starts fetching it if not.
pub fn file(url: &str, wake: &Wake) -> Option<PathBuf> {
    let from = url.to_owned();
    fetch(url, wake, move || get(&from))
}

/// The same for a file on another computer, which can take as long to answer.
pub fn shared(path: &Path, wake: &Wake) -> Option<PathBuf> {
    let from = path.to_owned();
    fetch(&path.to_string_lossy(), wake, move || {
        let mut bytes = vec![];
        std::fs::File::open(from).ok()?.take(LARGEST as u64 + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() <= LARGEST).then_some(bytes)
    })
}

fn fetch(
    url: &str,
    wake: &Wake,
    get: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
) -> Option<PathBuf> {
    let mut fetched = FETCHED.lock().ok()?;
    if let Some(known) = fetched.get(url) {
        return known.clone();
    }
    let number = fetched.len();
    fetched.insert(url.to_owned(), None);
    let (url, wake) = (url.to_owned(), wake.clone());
    std::thread::spawn(move || {
        let Some(bytes) = get() else { return };
        let folder = std::env::temp_dir().join("MarkDown").join("web");
        let path = folder.join(format!("{}-{number}", std::process::id()));
        if std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, bytes)).is_err() {
            return;
        }
        if let Ok(mut fetched) = FETCHED.lock() {
            fetched.insert(url, Some(path));
            ARRIVED.fetch_add(1, Ordering::Release);
        }
        wake();
    });
    None
}

/// Forget what failed, so that it is tried again.
pub fn retry() {
    if let Ok(mut fetched) = FETCHED.lock() {
        fetched.retain(|_, path| path.is_some());
    }
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by WinHTTP and is closed only here.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Asking for a length and no buffer gives pointers into the address.
fn wanted() -> URL_COMPONENTS {
    URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        ..Default::default()
    }
}

/// The site an address leads to, as read by what will fetch it: an address can
/// be written to look like another's.
pub fn site(url: &str) -> Option<String> {
    let wide: Vec<u16> = url.encode_utf16().collect();
    let mut parts = wanted();
    // SAFETY: the name points into `wide`, which outlives it, with its length.
    unsafe {
        WinHttpCrackUrl(&wide, 0, &mut parts).ok()?;
        let name = parts.lpszHostName;
        if name.is_null() {
            return None;
        }
        let name = std::slice::from_raw_parts(name.0, parts.dwHostNameLength as usize);
        Some(String::from_utf16_lossy(name)).filter(|n| !n.is_empty())
    }
}

fn get(url: &str) -> Option<Vec<u8>> {
    let wide: Vec<u16> = url.encode_utf16().collect();
    let mut parts = wanted();
    // SAFETY: every pointer below is to a live local of the size given, and the
    // parts of the address point into `wide`, which outlives them.
    unsafe {
        WinHttpCrackUrl(&wide, 0, &mut parts).ok()?;
        let text = |from: windows::core::PWSTR, length: u32| {
            if from.is_null() {
                return String::new();
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(from.0, length as usize))
        };
        let host = HSTRING::from(text(parts.lpszHostName, parts.dwHostNameLength));
        let mut path = text(parts.lpszUrlPath, parts.dwUrlPathLength);
        path += &text(parts.lpszExtraInfo, parts.dwExtraInfoLength);

        let session = Handle::new(WinHttpOpen(
            &HSTRING::from(concat!("MarkDown/", env!("CARGO_PKG_VERSION"))),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 20_000).ok()?;
        let server = Handle::new(WinHttpConnect(session.0, &host, parts.nPort, 0))?;
        let secure = parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            &HSTRING::from("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) },
        ))?;
        let off = (WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).to_ne_bytes();
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off)).ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;

        let (mut status, mut length) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut length,
            std::ptr::null_mut(),
        )
        .ok()?;
        if status != 200 {
            return None;
        }

        let mut body = vec![];
        let mut part = vec![0u8; 64 << 10];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read).ok()?;
            if read == 0 {
                return Some(body);
            }
            body.extend_from_slice(&part[..read as usize]);
            if body.len() > LARGEST {
                return None;
            }
        }
    }
}
