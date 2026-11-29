fn main() {
    let n: usize = 10_000_000;
    let mut flags: Vec<i64> = vec![1; n + 1];
    flags[0] = 0;
    flags[1] = 0;
    let mut i = 2;
    while i * i <= n {
        if flags[i] == 1 {
            let mut j = i * i;
            while j <= n {
                flags[j] = 0;
                j += i;
            }
        }
        i += 1;
    }
    let mut count: i64 = 0;
    for k in 0..=n {
        count += flags[k];
    }
    println!("{}", count);
}
