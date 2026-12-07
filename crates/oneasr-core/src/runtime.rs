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
