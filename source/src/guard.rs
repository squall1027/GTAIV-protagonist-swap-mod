//! The mod calls the game's own routines (to read a character's looks, ask for their files,
//! dress the player, use its composer). For a character the game has not fully loaded, such a
//! call can fault inside the game and end it at once (seen 2026-12-08: Lucia switched to
//! Bae-Luxe, the log stopped right there). The game ends itself in two ways: an access
//! violation (0xC0000005), or — more often here — an internal assertion that raises a
//! breakpoint (0x80000003, an `int3` in its fatal thunk at game+0x9d9c1f). Every such call goes
//! through [`call`]: it saves the thread's stack and callee-saved registers, and a vectored
//! exception handler turns either of those inside the call into a return of `None` — the call
//! is left out, written to the log, and the game goes on. Only the mod's own calls are guarded,
//! only on the thread that made them; a fault anywhere else is left to the game as before.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

/// The stack and registers at the moment before the guarded call, and where to go on a fault.
#[repr(C)]
struct Saved {
    rsp: u64,
    rbp: u64,
    rbx: u64,
    rsi: u64,
    rdi: u64,
    r12: u64,
    r13: u64,
    r14: u64,
    r15: u64,
    recover: u64,
}

struct Slot(UnsafeCell<Saved>);
unsafe impl Sync for Slot {}
static SAVE: Slot = Slot(UnsafeCell::new(Saved { rsp: 0, rbp: 0, rbx: 0, rsi: 0, rdi: 0, r12: 0, r13: 0, r14: 0, r15: 0, recover: 0 }));
/// 1 while a guarded call is on the stack; the thread that made it; whether the last one
/// faulted; the address the fault touched.
static ARMED: AtomicU32 = AtomicU32::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static FAULTED: AtomicU32 = AtomicU32::new(0);
static FAULT_ADDR: AtomicUsize = AtomicUsize::new(0);
static FAULT_CODE: AtomicU32 = AtomicU32::new(0);

/// Registers the handler, first in line so it sees a fault before the runtime's own handlers.
pub fn install() -> bool {
    !unsafe { AddVectoredExceptionHandler(1, Some(handler)) }.is_null()
}

unsafe extern "system" fn handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    const AV: i32 = 0xC000_0005u32 as i32;
    const BREAKPOINT: i32 = 0x8000_0003u32 as i32;
    const NONCONTINUABLE: u32 = 1;
    if info.is_null() || (*info).ExceptionRecord.is_null() || (*info).ContextRecord.is_null() {
        return 0;
    }
    let rec = unsafe { &*(*info).ExceptionRecord };
    if (rec.ExceptionCode != AV && rec.ExceptionCode != BREAKPOINT)
        || rec.ExceptionFlags & NONCONTINUABLE != 0
    {
        return 0;
    }
    if ARMED.load(Relaxed) != 1 || THREAD.load(Relaxed) != unsafe { GetCurrentThreadId() } {
        return 0;
    }
    // Back to the moment before the call, into the trampoline's fault path.
    let s = unsafe { &*SAVE.0.get() };
    let ctx = unsafe { &mut *(*info).ContextRecord };
    ctx.Rsp = s.rsp;
    ctx.Rbp = s.rbp;
    ctx.Rbx = s.rbx;
    ctx.Rsi = s.rsi;
    ctx.Rdi = s.rdi;
    ctx.R12 = s.r12;
    ctx.R13 = s.r13;
    ctx.R14 = s.r14;
    ctx.R15 = s.r15;
    ctx.Rip = s.recover;
    ctx.Rax = 0;
    FAULTED.store(1, Relaxed);
    FAULT_ADDR.store(rec.ExceptionAddress as usize, Relaxed);
    FAULT_CODE.store(rec.ExceptionCode as u32, Relaxed);
    -1 // EXCEPTION_CONTINUE_EXECUTION
}

/// Calls the game's routine at `f` with up to six integer arguments (the x64 Windows ABI the
/// game's routines use). `None`: the call faulted inside the game and was left out; `what`
/// names it for the log. A call made while another guarded call is on the stack goes plainly.
pub unsafe fn call(f: usize, args: [u64; 6], what: &str) -> Option<u64> {
    if f < 0x1_0000 {
        return None;
    }
    if ARMED.swap(1, Relaxed) == 1 {
        let plain: unsafe extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(f) };
        return Some(unsafe { plain(args[0], args[1], args[2], args[3], args[4], args[5]) });
    }
    THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
    let result: u64;
    unsafe {
        std::arch::asm!(
            // The stack and every register the caller expects kept, for the handler to restore.
            "mov [rsi + 0x00], rsp",
            "mov [rsi + 0x08], rbp",
            "mov [rsi + 0x10], rbx",
            "mov [rsi + 0x18], rsi",
            "mov [rsi + 0x20], rdi",
            "mov [rsi + 0x28], r12",
            "mov [rsi + 0x30], r13",
            "mov [rsi + 0x38], r14",
            "mov [rsi + 0x40], r15",
            "lea rax, [rip + 2f]",
            "mov [rsi + 0x48], rax",
            // The call's frame: 32 bytes of shadow space, the 5th and 6th arguments behind it.
            "and rsp, -16",
            "sub rsp, 0x30",
            "mov rcx, [r13 + 0x00]",
            "mov rdx, [r13 + 0x08]",
            "mov r8, [r13 + 0x10]",
            "mov r9, [r13 + 0x18]",
            "mov rax, [r13 + 0x20]",
            "mov [rsp + 0x20], rax",
            "mov rax, [r13 + 0x28]",
            "mov [rsp + 0x28], rax",
            "call r14",
            "jmp 3f",
            "2:", // the handler lands here: the stack and registers are as before the call
            "xor eax, eax",
            "3:",
            "mov dword ptr [rdi], 0",
            "mov rsp, [rsi + 0x00]",
            "mov rbp, [rsi + 0x08]",
            "mov rbx, [rsi + 0x10]",
            "mov rsi, [rsi + 0x18]",
            "mov rdi, [rsi + 0x20]",
            "mov r12, [rsi + 0x28]",
            "mov r13, [rsi + 0x30]",
            "mov r14, [rsi + 0x38]",
            "mov r15, [rsi + 0x40]",
            in("rsi") SAVE.0.get(),
            in("rdi") ARMED.as_ptr(),
            in("r13") args.as_ptr(),
            in("r14") f,
            lateout("rax") result,
            out("rcx") _,
            out("rdx") _,
            out("r8") _,
            out("r9") _,
            out("r10") _,
            out("r11") _,
        );
    }
    if FAULTED.swap(0, Relaxed) == 1 {
        let code = FAULT_CODE.load(Relaxed);
        let kind = if code == 0x8000_0003 { "asserted (breakpoint)" } else { "faulted" };
        crate::log(&format!(
            "crash guard: the game {kind} in {what} (routine at {f:#x}, code {code:#010x}, at {:#x}): the call was left out, the game goes on",
            FAULT_ADDR.load(Relaxed)
        ));
        return None;
    }
    Some(result)
}