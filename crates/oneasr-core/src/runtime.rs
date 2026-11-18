pub fn init_runtime() {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    let workers = if cores <= 2 { 1 } else { cores - 1 };

    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .thread_name(|i| format!("oneasr-compute-{i}"))
        .build_global();
}

pub fn demote_current_thread() {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut core::ffi::c_void;
            fn SetThreadPriority(thread: *mut core::ffi::c_void, priority: i32) -> i32;
        }

        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), -1);
        }
    }
}
