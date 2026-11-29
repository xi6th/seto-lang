fn main() {
    let mut best: i64 = 0;
    let mut best_start: i64 = 0;
    for start in 1..300000i64 {
        let mut n = start;
        let mut steps: i64 = 0;
        while n != 1 {
            if n % 2 == 0 { n /= 2 } else { n = 3 * n + 1 }
            steps += 1;
        }
        if steps > best {
            best = steps;
            best_start = start;
        }
    }
    println!("{} {}", best_start, best);
}
