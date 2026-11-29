fn main() {
    let size: i64 = 600;
    let limit: i64 = 200;
    let mut inside: i64 = 0;
    for py in 0..size {
        let ci = 2.0 * py as f64 / size as f64 - 1.0;
        for px in 0..size {
            let cr = 3.0 * px as f64 / size as f64 - 2.0;
            let (mut zr, mut zi) = (0.0f64, 0.0f64);
            let mut k = 0;
            while k < limit && zr * zr + zi * zi <= 4.0 {
                let t = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = t;
                k += 1;
            }
            if k == limit { inside += 1; }
        }
    }
    println!("{}", inside);
}
