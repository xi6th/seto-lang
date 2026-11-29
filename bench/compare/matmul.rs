fn main() {
    let n: usize = 250;
    let a: Vec<i64> = (0..n * n).map(|i| ((i * 7 + 3) % 10) as i64).collect();
    let b: Vec<i64> = (0..n * n).map(|i| ((i * 5 + 1) % 10) as i64).collect();
    let mut c = vec![0i64; n * n];
    for i in 0..n {
        for j in 0..n {
            let mut s = 0i64;
            for k in 0..n {
                s += a[i * n + k] * b[k * n + j];
            }
            c[i * n + j] = s;
        }
    }
    let total: i64 = c.iter().sum();
    println!("{}", total);
}
