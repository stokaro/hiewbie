use hiewbie_decoder_index_measure::{measure, measure_lookup, metric, prepare, prepare_lookup};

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
    let mut args = std::env::args().skip(1);
    let argument = args
        .next()
        .expect("expected a checkpoint case or --lookup CASE");
    let lookup = argument == "--lookup";
    let case = if lookup {
        args.next().expect("expected a lookup case")
    } else {
        argument
    }
    .parse::<u32>()
    .unwrap();
    let (begin, run): (extern "C" fn(u32), extern "C" fn(u32)) = if lookup {
        (prepare_lookup, measure_lookup)
    } else {
        assert!(case < 16);
        (prepare, measure)
    };
    begin(case);
    let start = std::time::Instant::now();
    let cpu_start = thread_cpu_ns();
    run(case);
    let cpu = thread_cpu_ns() - cpu_start;
    let elapsed = start.elapsed().as_nanos();
    // Snapshot the counters before allocating any space to publish the result.
    let metrics: [_; 9] = std::array::from_fn(|selector| metric(selector as u32));
    println!("{{\"case\":{case},\"wall_ns\":{elapsed},\"cpu_ns\":{cpu},\"metrics\":{metrics:?}}}");
}
