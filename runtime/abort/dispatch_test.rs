// Host bridge for one intercepted EL0 request.
mod handler;
use handler::{Decision, Record};

fn main() {
    let mut args = std::env::args().skip(1);
    let pid = args.next().unwrap().parse().unwrap();
    let esr = args.next().unwrap().parse().unwrap();
    let mut x = [0; 31];
    for reg in [16, 0, 1, 2] {
        x[reg] = args.next().unwrap().parse().unwrap();
    }
    let mut task = Record::default();
    match task.handle(pid, esr, &x) {
        Decision::Terminate(signal) => {
            assert_eq!(task.signal(), Some(signal));
            println!("{}", signal as u8);
        }
        other => panic!("unexpected request: {other:?}"),
    }
}
