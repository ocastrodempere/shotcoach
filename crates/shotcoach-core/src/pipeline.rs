//! Shared shot math for the match pipeline: the tracked-point type and
//! the least-squares quadratic fit used to recover shot arcs.

use crate::img::solve_linear;

/// Tracked point: (frame, x, y), with x/y in image coordinates.
pub type Point3 = (i64, f64, f64);

/// Least-squares quadratic fit `y = a x^2 + b x + c` (centred for stability).
pub fn polyfit2(xs: &[f64], ys: &[f64]) -> Option<[f64; 3]> {
    let n = xs.len();
    if n < 3 {
        return None;
    }
    let mean = xs.iter().sum::<f64>() / n as f64;
    let t: Vec<f64> = xs.iter().map(|x| x - mean).collect();
    let mut s = [0.0f64; 5];
    let mut rhs = [0.0f64; 3];
    for i in 0..n {
        let mut p = 1.0;
        for k in 0..5 {
            s[k] += p;
            p *= t[i];
        }
        rhs[0] += ys[i] * t[i] * t[i];
        rhs[1] += ys[i] * t[i];
        rhs[2] += ys[i];
    }
    let a = vec![
        vec![s[4], s[3], s[2]],
        vec![s[3], s[2], s[1]],
        vec![s[2], s[1], s[0]],
    ];
    let sol = solve_linear(a, rhs.to_vec())?;
    let (a2, b2, c2) = (sol[0], sol[1], sol[2]);
    // Convert back from t = x - mean.
    let a = a2;
    let b = b2 - 2.0 * a2 * mean;
    let c = c2 - b2 * mean + a2 * mean * mean;
    Some([a, b, c])
}
