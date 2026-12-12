use hiewbie_decoder_index_measure::{measure, metric, prepare};

fn thread_cpu_ns() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // clock_gettime initializes a valid timespec through this pointer on success.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(result, 0);
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}

fn main() {
    let case = std::env::args().nth(1).unwrap().parse::<u32>().unwrap();
    assert!(case < 16);
    prepare(case);
    let start = std::time::Instant::now();
    let cpu_start = thread_cpu_ns();
    measure(case);
    let cpu = thread_cpu_ns() - cpu_start;
    let elapsed = start.elapsed().as_nanos();
    let metrics: Vec<_> = (0..9).map(|selector| metric(selector)).collect();
    println!("{{\"case\":{case},\"wall_ns\":{elapsed},\"cpu_ns\":{cpu},\"metrics\":{metrics:?}}}");
}
