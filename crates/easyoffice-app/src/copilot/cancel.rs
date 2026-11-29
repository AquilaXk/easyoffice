//! 요청 ID 기반 모델 소켓 취소 신호 레지스트리 (블로킹 HTTP/TLS 소켓 즉시 종료 및 선행 취소 기억).

use easyoffice_formats::EasyOfficeError;
use std::collections::{HashMap, VecDeque};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

pub const MAX_REQUEST_ID_BYTES: usize = 64;
const MAX_LIVE_REQUESTS: usize = 64;
const MAX_EARLY_CANCELS: usize = 32;
pub const CANCELLED_MESSAGE: &str = "요청을 취소했습니다.";

#[derive(Default)]
struct CancelSlot {
    cancelled: AtomicBool,
    socket: Mutex<Option<TcpStream>>,
}

/// 단일 모델 요청의 스레드 안전 취소 토큰.
#[derive(Clone, Default)]
pub struct CancelHandle(Arc<CancelSlot>);

impl PartialEq for CancelHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CancelHandle {}

impl std::fmt::Debug for CancelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CancelHandle(cancelled={})", self.is_cancelled())
    }
}

impl CancelHandle {
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err(CANCELLED_MESSAGE.to_string())
        } else {
            Ok(())
        }
    }

    /// 연결된 TCP 소켓을 등록한다. 이미 취소 신호가 세워져 있으면 즉시 양방향 종료한다.
    pub fn attach(&self, stream: &TcpStream) {
        if let Ok(dup) = stream.try_clone() {
            *self.0.socket.lock().unwrap_or_else(PoisonError::into_inner) = Some(dup);
        }
        if self.is_cancelled() {
            self.shutdown_attached();
        }
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        self.shutdown_attached();
    }

    fn shutdown_attached(&self) {
        if let Some(stream) = self
            .0
            .socket
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

struct CancelRegistry {
    active: HashMap<String, CancelHandle>,
    early_queue: VecDeque<String>,
}

static REGISTRY: LazyLock<Mutex<CancelRegistry>> = LazyLock::new(|| {
    Mutex::new(CancelRegistry {
        active: HashMap::with_capacity(MAX_LIVE_REQUESTS),
        early_queue: VecDeque::with_capacity(MAX_EARLY_CANCELS),
    })
});

fn lock_registry() -> std::sync::MutexGuard<'static, CancelRegistry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn validate_request_id(raw: &str) -> Result<&str, EasyOfficeError> {
    let id = raw.trim();
    let valid = !id.is_empty()
        && id.len() <= MAX_REQUEST_ID_BYTES
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if valid {
        Ok(id)
    } else {
        Err(EasyOfficeError::InvalidArgument(
            "requestId는 영숫자·-·_ 64자 이하여야 합니다.".to_string(),
        ))
    }
}

/// RAII 수명 가드: 스코프 종료 시 활성 요청 슬롯을 자동 해제한다.
pub struct RequestGuard {
    id: String,
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        lock_registry().active.remove(&self.id);
    }
}

/// 요청 ID를 등록하고 `CancelHandle`과 RAII 해제 가드를 돌려준다.
/// 등록 전 먼저 도착한 취소 요청이 있으면 이미 취소된 핸들을 반환한다.
pub fn register(id: &str) -> Result<(CancelHandle, RequestGuard), EasyOfficeError> {
    let id = validate_request_id(id)?;
    let handle = CancelHandle::default();
    let mut reg = lock_registry();
    if reg.active.contains_key(id) {
        return Err(EasyOfficeError::InvalidArgument(
            "이미 진행 중인 requestId입니다.".to_string(),
        ));
    }
    if reg.active.len() >= MAX_LIVE_REQUESTS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "동시에 진행할 수 있는 코파일럿 요청이 상한({MAX_LIVE_REQUESTS}개)을 넘었습니다."
        )));
    }
    if let Some(pos) = reg.early_queue.iter().position(|queued| queued == id) {
        reg.early_queue.remove(pos);
        handle.cancel();
    }
    reg.active.insert(id.to_string(), handle.clone());
    Ok((handle, RequestGuard { id: id.to_string() }))
}

/// 진행 중인 요청을 즉시 중단한다. 아직 등록 전이면 제한된 선행 큐에 기억한다.
pub fn cancel_request(id: &str) -> Result<bool, EasyOfficeError> {
    let id = validate_request_id(id)?;
    let mut reg = lock_registry();
    if let Some(handle) = reg.active.get(id) {
        handle.cancel();
        return Ok(true);
    }
    if reg.early_queue.len() >= MAX_EARLY_CANCELS {
        reg.early_queue.pop_front();
    }
    reg.early_queue.push_back(id.to_string());
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn request_id_is_bounded_and_ascii() {
        assert!(validate_request_id("cp-lz3k_1").is_ok());
        for bad in [
            "",
            "  ",
            "a b",
            "한글",
            "a/b",
            &"x".repeat(MAX_REQUEST_ID_BYTES + 1),
        ] {
            assert!(validate_request_id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn cancel_closes_the_attached_socket_and_early_cancel_is_remembered() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (handle, guard) = register("unit-live-1").unwrap();
        handle.attach(&stream);
        assert!(cancel_request("unit-live-1").unwrap());
        assert!(handle.is_cancelled());
        let mut buf = [0u8; 1];
        let n = std::io::Read::read(&mut &stream, &mut buf).unwrap_or(0);
        assert_eq!(n, 0, "a shut down socket reads as closed");
        drop(guard);
        assert!(
            !cancel_request("unit-live-1").unwrap(),
            "gone after the guard drops"
        );

        assert!(!cancel_request("unit-early-1").unwrap());
        let (late, _guard) = register("unit-early-1").unwrap();
        assert!(
            late.is_cancelled(),
            "a cancel that arrived first still applies"
        );
    }

    #[test]
    fn duplicate_live_id_is_rejected() {
        let (_h, _g) = register("unit-dup-1").unwrap();
        assert!(register("unit-dup-1").is_err());
    }
}
