//! Battery, CPU and memory readings for the header and the pill.

use serde::Serialize;
use std::sync::Mutex;

#[derive(Serialize)]
pub struct SystemStats {
    /// Whole-machine CPU load since the previous call, 0-100.
    pub cpu: u8,
    /// Physical memory in use, 0-100.
    pub memory: u8,
    /// `None` on machines without a battery.
    pub battery: Option<u8>,
    pub charging: bool,
}

#[cfg(windows)]
#[tauri::command]
pub fn system_stats() -> SystemStats {
    #[repr(C)]
    #[derive(Default)]
    struct PowerStatus {
        ac_line: u8,
        battery_flag: u8,
        percent: u8,
        system_flag: u8,
        life_time: u32,
        full_life_time: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        rest: [u64; 7],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
        fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    }

    /// (idle, total) ticks from the previous call.
    static PREVIOUS: Mutex<(u64, u64)> = Mutex::new((0, 0));

    let mut power = PowerStatus::default();
    let mut memory = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        ..Default::default()
    };
    let (mut idle, mut kernel, mut user) = (0u64, 0u64, 0u64);
    let (has_power, has_times) = unsafe {
        GlobalMemoryStatusEx(&mut memory);
        (
            GetSystemPowerStatus(&mut power) != 0,
            GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0,
        )
    };

    let mut cpu = 0;
    if has_times {
        // Kernel time already includes idle time.
        let total = kernel + user;
        if let Ok(mut prev) = PREVIOUS.lock() {
            let (d_idle, d_total) = (idle.saturating_sub(prev.0), total.saturating_sub(prev.1));
            if prev.1 != 0 && d_total > 0 {
                cpu = (100 - (d_idle * 100 / d_total).min(100)) as u8;
            }
            *prev = (idle, total);
        }
    }

    // Flag 128 means "no system battery"; 255 means unknown.
    let battery = (has_power && power.battery_flag & 128 == 0 && power.percent <= 100)
        .then_some(power.percent);

    SystemStats {
        cpu,
        memory: memory.load.min(100) as u8,
        battery,
        charging: power.ac_line == 1,
    }
}

#[cfg(not(windows))]
#[tauri::command]
pub fn system_stats() -> SystemStats {
    let _unused: Option<Mutex<()>> = None;
    SystemStats {
        cpu: 0,
        memory: 0,
        battery: None,
        charging: false,
    }
}
