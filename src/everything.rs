//! Everything IPC v1 (Unicode). Layout from voidtools' ipc/everything_ipc.h.
//! Only the existing search worker waits. WM_COPYDATA just copies a bounded reply.
use crate::search::{Action, Item};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const QUERY_W: usize = 2;
const LIMIT: u32 = 32;
const MAX_BYTES: usize = 3 * 1024 * 1024;
const TAG: usize = 0x4500_0000;
const INVALID: &str = "Некорректный ответ Everything";
const CANCELLED: &str = "cancelled";

struct Pending {
    id: usize,
    tx: mpsc::SyncSender<Vec<u8>>,
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn packet(reply: HWND, id: u32, text: &str) -> Vec<u8> {
    // IPC handles occupy a DWORD even in the 64-bit protocol.
    let mut bytes = Vec::with_capacity(22 + text.len() * 2);
    for value in [reply.0 as u32, id, 0, 0, LIMIT] {
        bytes.extend(value.to_le_bytes());
    }
    for unit in text.encode_utf16().chain(Some(0)) {
        bytes.extend(unit.to_le_bytes());
    }
    bytes
}

/// The payload is owned by Windows and is valid only during WM_COPYDATA.
pub unsafe fn receive(cds: &COPYDATASTRUCT) -> Option<bool> {
    if cds.dwData & 0xff00_0000 != TAG {
        return None;
    }
    let mut pending = PENDING.lock().unwrap();
    let Some(job) = pending.as_ref().filter(|j| j.id == cds.dwData) else {
        return Some(false);
    };
    let bytes = if cds.lpData.is_null() || cds.cbData as usize > MAX_BYTES {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(cds.lpData.cast::<u8>(), cds.cbData as usize) }.to_vec()
    };
    let sent = job.tx.try_send(bytes).is_ok();
    *pending = None;
    Some(sent)
}

fn dword(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(pos..pos + 4)?.try_into().ok()?))
}

fn decode(data: &[u8]) -> Option<Vec<Item>> {
    // LISTW has seven DWORDs followed by numitems ITEMW triples.
    let count = dword(data, 20)?;
    if count > LIMIT || data.len() > MAX_BYTES {
        return None;
    }
    let strings = 28 + count as usize * 12;
    if data.len() < strings {
        return None;
    }
    let string = |field| {
        let start = dword(data, field)? as usize;
        if start < strings || start % 2 != 0 {
            return None;
        }
        let mut units = Vec::new();
        for pair in data.get(start..)?.chunks_exact(2).take(32768) {
            let unit = u16::from_le_bytes([pair[0], pair[1]]);
            if unit == 0 {
                return String::from_utf16(&units).ok();
            }
            units.push(unit);
        }
        None
    };
    let mut items = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let row = 28 + i * 12;
        let flags = dword(data, row)?;
        let name = string(row + 4)?;
        let dir = string(row + 8)?;
        let drive = flags & 2 != 0;
        if name.is_empty() || name.chars().chain(dir.chars()).any(char::is_control) {
            continue;
        }
        let path = if drive && dir.is_empty() {
            format!("{}\\", name.trim_end_matches('\\'))
        } else {
            if name.contains(['\\', '/', ':']) || matches!(name.as_str(), "." | "..") {
                continue;
            }
            format!("{}\\{}", dir.trim_end_matches('\\'), name)
        };
        if !std::path::Path::new(&path).is_absolute() || path.starts_with(r"\\.\") {
            continue;
        }
        // No filesystem or icon lookups on the UI thread, including UNC shares.
        let mut it = Item::new(name, &path, None, 0, Action::Open(path.clone()));
        it.glyph = Some(if flags & 3 != 0 {
            '\u{E8B7}'
        } else {
            '\u{E7C3}'
        });
        it.file = Some(path);
        items.push(it);
    }
    Some(items)
}

fn wait(rx: &mpsc::Receiver<Vec<u8>>, seq: &AtomicU64, ticket: u64) -> Result<Vec<Item>, String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while seq.load(Ordering::SeqCst) == ticket {
        if Instant::now() >= deadline {
            return Err("Нет ответа от Everything. Проверьте состояние индекса.".into());
        }
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(data) => {
                if seq.load(Ordering::SeqCst) != ticket {
                    return Err(CANCELLED.into());
                }
                let mut items = decode(&data).ok_or(INVALID)?;
                if items.is_empty() {
                    items.push(Item::new(
                        "Ничего не найдено",
                        "Измените запрос или проверьте индекс Everything",
                        None,
                        0,
                        Action::Nothing,
                    ));
                }
                return Ok(items);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    Err(CANCELLED.into())
}

fn request(
    target: HWND,
    reply: HWND,
    text: &str,
    seq: &AtomicU64,
    ticket: u64,
) -> Result<Vec<Item>, String> {
    if seq.load(Ordering::SeqCst) != ticket {
        return Err(CANCELLED.into());
    }
    let id = TAG | (ticket as usize & 0x00ff_ffff);
    let mut bytes = packet(reply, id as u32, text);
    let cds = COPYDATASTRUCT {
        dwData: QUERY_W,
        cbData: bytes.len() as u32,
        lpData: bytes.as_mut_ptr().cast(),
    };
    let (tx, rx) = mpsc::sync_channel(1);
    *PENDING.lock().unwrap() = Some(Pending { id, tx });
    let mut accepted = 0;
    let sent = unsafe {
        SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(reply.0 as usize),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            300,
            Some(&mut accepted),
        )
    };
    let result = if sent.0 == 0 || accepted == 0 {
        Err("Everything не принял запрос. Проверьте, что обе программы запущены с одинаковыми правами.".to_string())
    } else {
        wait(&rx, seq, ticket)
    };
    let mut pending = PENDING.lock().unwrap();
    if pending.as_ref().is_some_and(|job| job.id == id) {
        *pending = None;
    }
    result
}

pub fn search(reply: HWND, text: &str, seq: &AtomicU64, ticket: u64) -> Result<Vec<Item>, String> {
    let target = unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), None) };
    match target {
        Ok(h) => request(h, reply, text, seq, ticket),
        Err(_) => Ok(vec![Item::new(
            "Запустите Everything",
            "Enter — открыть страницу загрузки voidtools",
            None,
            0,
            Action::Open("https://www.voidtools.com/downloads/".into()),
        )]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Foundation::LRESULT,
        UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    };

    fn sample(flags: u32) -> Vec<u8> {
        let mut data = Vec::new();
        for n in [0u32, 1, 1, 0, 1, 1, 0, flags, 40, 52] {
            data.extend(n.to_le_bytes());
        }
        for unit in "отчёт\0C:\\Мои файлы\0".encode_utf16() {
            data.extend(unit.to_le_bytes());
        }
        data
    }

    #[test]
    fn bounded_unicode_results() {
        assert!(decode(&[0; 28]).unwrap().is_empty());
        let mut data = sample(1);
        assert_eq!(
            decode(&data).unwrap()[0].file.as_deref(),
            Some(r"C:\Мои файлы\отчёт")
        );
        for end in 0..data.len() {
            assert!(decode(&data[..end]).is_none());
        }
        for offset in [0u32, 41, u32::MAX] {
            data[32..36].copy_from_slice(&offset.to_le_bytes());
            assert!(decode(&data).is_none());
        }
        let mut data = vec![0; 28 + 12 * (LIMIT as usize + 1)];
        data[20..24].copy_from_slice(&(LIMIT + 1).to_le_bytes());
        assert!(decode(&data).is_none());
    }

    unsafe extern "system" fn fake(
        h: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        unsafe {
            if msg != WM_COPYDATA {
                return DefSubclassProc(h, msg, wp, lp);
            }
            let cds = &*(lp.0 as *const COPYDATASTRUCT);
            if cds.dwData != QUERY_W {
                return LRESULT(receive(cds).unwrap_or(false) as isize);
            }
            let bytes = std::slice::from_raw_parts(cds.lpData.cast::<u8>(), cds.cbData as usize);
            let Some(id) = dword(bytes, 4) else {
                return LRESULT(0);
            };
            if dword(bytes, 0) != Some(wp.0 as u32)
                || dword(bytes, 16) != Some(LIMIT)
                || bytes.get(20..)
                    != Some(
                        "отчёт\0"
                            .encode_utf16()
                            .flat_map(u16::to_le_bytes)
                            .collect::<Vec<_>>()
                            .as_slice(),
                    )
            {
                return LRESULT(0);
            }
            let mut data = sample(0);
            for tag in [id.wrapping_sub(1), id] {
                let reply = COPYDATASTRUCT {
                    dwData: tag as usize,
                    cbData: data.len() as u32,
                    lpData: data.as_mut_ptr().cast(),
                };
                let accepted = SendMessageW(
                    HWND(wp.0 as _),
                    WM_COPYDATA,
                    Some(WPARAM(h.0 as usize)),
                    Some(LPARAM(&reply as *const _ as isize)),
                );
                if (accepted.0 != 0) != (tag == id) {
                    return LRESULT(0);
                }
            }
            LRESULT(1)
        }
    }

    #[test]
    fn copydata_round_trip_and_cancellation() {
        let seq = AtomicU64::new(17);
        let (_tx, rx) = mpsc::sync_channel(1);
        assert!(matches!(wait(&rx,&seq,16),Err(e) if e==CANCELLED));
        unsafe {
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert!(SetWindowSubclass(h, Some(fake), 1, 0).as_bool());
            let result = request(h, h, "отчёт", &seq, 17);
            let _ = RemoveWindowSubclass(h, Some(fake), 1);
            DestroyWindow(h).unwrap();
            assert!(
                matches!(&result.unwrap()[0].action,Action::Open(p) if p==r"C:\Мои файлы\отчёт")
            );
            assert!(PENDING.lock().unwrap().is_none());
        }
    }
}
